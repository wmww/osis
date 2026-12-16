//! Purge requests (spec/history.md §8, §2). Every question about one comes down
//! to two: does it name a delta (`names`), and does it have the right? The right has two readings:
//! `holds_right` by the role timeline, which what a request drops follows (`stands`,
//! `rejudge_purges`), and `authors_could`, by roles of any validity at any time, for what must not
//! turn on arrival (`could_stand`). A header never names role parts (`Header::validate`).

use super::{gone_of, hold_gone, list_gone, off_gone, purged_changed, unstrip, writes_of};
use crate::engine::Owned;
use crate::engine::records::{self, Rd};
use crate::engine::judge::Judge;
use crate::engine::{Core, State, Engine, Tx};
use crate::error::{Error, Result};
use osis_base::{Ak, CommitId, Tid, Ts};
use osis_commit::{AspectEntry, Header, PurgeItem};
use osis_perm::Point;
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A held request: its ID and header.
type Request = (CommitId, Arc<Header>);

/// Whether a request stamped `at` may name a delta on `ak` stamped `ts`: one stamped before it, or
/// any minting (`created.0`): a request destroying a thing drops every minting of it, so a later minting
/// is gone as the earlier ones (spec/history.md §11 Destruction).
fn stamped_before(at: Ts, ak: &Ak, ts: Ts) -> bool {
    ts < at || ak.as_str() == osis_commit::retention::CREATED
}

/// What a request judges a delta by (spec/history.md §8 Purge): its thing and aspect, its stamp
/// (`ts` and own source), its purge author and purge-by, its expiry, and whether it has writes of
/// its own. From the header where held (`of`), else for the copies a held snapshot carries of a
/// commit this node does not hold, from that snapshot's `Facts` (`carried`).
#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub tid: Tid,
    pub ak: Ak,
    pub ts: Ts,
    pub src: osis_crdt::Source,
    pub purge_author: Tid,
    pub by: osis_base::PurgeBy,
    pub expires: Option<u64>,
    pub own_writes: bool,
}

impl Target {
    /// Delta `a` of commit `c` (header `h`).
    pub(crate) fn of(h: &Header, a: &AspectEntry, c: &CommitId) -> Target {
        Target { tid: a.tid, ak: a.ak.clone(), ts: h.ts, src: h.form.own_source(h.author, *c), purge_author: h.purge_author(), by: a.purge_by, expires: h.expires, own_writes: h.kind.has_own_writes() }
    }

    /// The commit stamped `ts` of `src` on `(tid, ak)` as a snapshot states it (`snapshot::stated`:
    /// class `by`, `purge_author`): a snapshot carries no value of a delta with an expiry (spec/crdt.md
    /// §8), so one whose values it carries has none.
    pub(crate) fn carried(tid: Tid, ak: Ak, ts: Ts, src: osis_crdt::Source, by: osis_base::PurgeBy, purge_author: Tid) -> Target {
        Target { tid, ak, ts, src, purge_author, by, expires: None, own_writes: true }
    }
}

/// Whether `item` reaches delta `t` on its aspect: by its stamp, the whole aspect, or by its purge author.
fn reaches(item: &PurgeItem, t: &Target) -> bool {
    match item {
        PurgeItem::Commit { ts, src, .. } => *ts == t.ts && *src == t.src,
        PurgeItem::Aspect { .. } => true,
        PurgeItem::Author { author, .. } => t.purge_author == *author,
    }
}

/// Whether a request with header `p` names delta `t`: a delta with writes of its own (a
/// snapshot has none, so no request names it: it is never purged, its copies of purged writes go
/// as any carrying body's), an item on its aspect reaches it, it is stamped before the request,
/// and a purge request that expires reaches only deltas expiring no later than it
/// (spec/history.md §9); a release, which expires, drops every minting (spec/history.md §11 Destruction).
fn names_t(p: &Header, t: &Target) -> bool {
    t.own_writes
        && stamped_before(p.ts, &t.ak, t.ts)
        && (p.expires.is_none_or(|e| t.expires.is_some_and(|x| x <= e)))
        && p.purge.iter().any(|i| i.tid() == &t.tid && i.ak() == &t.ak && reaches(i, t))
}

/// `names_t` of delta `a` of commit `c` (header `ch`).
fn names(p: &Header, a: &AspectEntry, ch: &Header, c: &CommitId) -> bool {
    names_t(p, &Target::of(ch, a, c))
}

/// Whether a snapshot `who` would write now (author and purge author `who`) holds the right over
/// held body `(tid, ak)` of `c` (`holds_right` for a snapshot not written yet): `who`'s effective
/// role on the current grants at the judging time (`State::role_now`), which a stamp above every
/// held commit's is judged by, the write's own check keeping the last word. A purge-on-replace
/// cover asks it (`replace::judge`).
pub(super) fn would_hold_right(st: &State, who: &Tid, c: &CommitId, tid: &Tid, ak: &Ak) -> bool {
    let Some(m) = st.ix.commits.get(c) else { return false };
    let Some(a) = m.aspect(tid, ak).and_then(|ai| m.header.aspects.get(ai)) else { return false };
    Grade::of_role(st.role_now(who, &a.tid)).gives(a.purge_by, || m.view.purge_author == *who)
}

/// Whether a purge item is a destruction: a request on `created.0` by aspect (spec/history.md §11).
pub(crate) fn destroys(item: &PurgeItem) -> bool {
    matches!(item, PurgeItem::Aspect { ak, .. } if ak.as_str() == osis_commit::retention::CREATED)
}

/// Whether commit `pc` (header `p`: a purge request or a snapshot) holds the right over
/// delta `a` of a commit with header `ch` (spec/history.md §2): a request by its right as the
/// walk judges it along the path it states for the thing (admin; write where the delta's
/// purge-by is `writer`, or `author_or_admin` with the delta's purge author on its path), a
/// snapshot by its own validity and its author's role at its key. A function of the walk, the
/// void set and the headers, so any node holding them judges alike, in any arrival order;
/// `rejudge_purges` follows it when those change.
pub(super) fn holds_right(core: &State, p: &Header, pc: &CommitId, a: &AspectEntry, ch: &Header) -> bool {
    let purge_author = ch.purge_author();
    right_holds(core, p, pc, &Right { tid: a.tid, ak: a.ak.clone(), by: a.purge_by, purge_author })
}

/// `holds_right` over delta `t`.
fn holds_right_t(core: &Core, p: &Header, pc: &CommitId, t: &Target) -> bool {
    right_holds(core, p, pc, &Right { tid: t.tid, ak: t.ak.clone(), by: t.by, purge_author: t.purge_author })
}

/// What the right over a delta depends on: its thing and aspect, purge-by and purge author.
struct Right {
    tid: Tid,
    ak: Ak,
    by: osis_base::PurgeBy,
    purge_author: Tid,
}

/// The role a request (or a snapshot) holds on one `(thing, aspect)` it may drop
/// deltas of, whatever the delta (spec/history.md §2): admin, write or none. Which deltas it
/// gives the right over follows from the delta's purge-by and purge author alone (`gives`), so a
/// right moves only as this does: what the rights table follows (`Rights`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Grade(u8);

impl Grade {
    const WRITE: u8 = 1;
    const ADMIN: u8 = 2;

    fn of(admin: bool, write: bool) -> Grade {
        Grade((u8::from(write) * Grade::WRITE) | (u8::from(admin) * Grade::ADMIN))
    }

    fn of_role(role: Option<osis_base::Role>) -> Grade {
        match role {
            Some(osis_base::Role::Admin) => Grade::of(true, true),
            Some(osis_base::Role::Write) => Grade::of(false, true),
            _ => Grade::default(),
        }
    }

    /// Its persisted byte (`index::meta_row`).
    pub(crate) fn byte(self) -> u8 {
        self.0
    }

    pub(crate) fn from_byte(b: u8) -> Grade {
        Grade(b & (Grade::WRITE | Grade::ADMIN))
    }

    /// Whether it gives the right over a delta of purge-by `by`, `on_path` telling whether the
    /// delta's purge author is one it may drop by author.
    fn gives(self, by: osis_base::PurgeBy, on_path: impl FnOnce() -> bool) -> bool {
        self.0 & Grade::ADMIN != 0 || self.0 & Grade::WRITE != 0 && (by.writer() || by.author() && on_path())
    }
}

/// The `(thing, aspect)`s request header `p` has items on, each once, in item order: what its
/// grades are listed by (`grades`).
pub(crate) fn named_aspects(p: &Header) -> Vec<(Tid, Ak)> {
    let mut out: Vec<(Tid, Ak)> = Vec::new();
    for i in p.purge.iter() {
        if !out.iter().any(|(t, a)| t == i.tid() && a == i.ak()) {
            out.push((*i.tid(), i.ak().clone()));
        }
    }
    out
}

/// What the per-commit indexes read of request `pc`'s header (`p`): its meta's where held,
/// else as decided now.
fn view_of(core: &State, p: &Header, pc: &CommitId) -> Arc<crate::engine::View> {
    match core.ix.commits.get(pc) {
        Some(m) => m.view.clone(),
        None => Arc::new(crate::engine::View::of(p, crate::apply::paths::decided(core, p, &BTreeMap::new()))),
    }
}

/// The grade commit `pc` (header `p`) holds on `(tid, ak)` (spec/history.md §2): none while void;
/// a snapshot its author's role on `tid` just before its key while its part there is
/// valid; a request its right as the walk judges its item there along the path it states for
/// the thing (`judge_right`: a point query over what is held, the request held yet or not; a
/// writer checks its own before it applies, its split paths opened by the roles secrets it
/// holds), read through the walk's verdicts on `pc` alone (`held::Timelines::verdicts`).
pub(crate) fn grade(core: &State, p: &Header, pc: &CommitId, tid: &Tid, ak: &Ak) -> Grade {
    if core.ix.void.contains(pc) {
        return Grade::default();
    }
    if p.kind.is_compaction() {
        let valid = core.ix.commits.get(pc).is_some_and(|m| m.aspect(tid, ak).is_some_and(|ai| m.valid_at(ai)));
        let at = osis_perm::At::before(Point { ts: p.ts, node: p.author, commit: *pc });
        return if valid { Grade::of_role(core.timelines().role(&p.author, tid, at)) } else { Grade::default() };
    }
    // its items on one (thing, aspect) are one request there: one path, one right
    let Some(j) = p.purge.iter().position(|it| it.tid() == tid && it.ak() == ak) else { return Grade::default() };
    let view = view_of(core, p, pc);
    let reading = crate::apply::validity::reading_of(core, pc, p, &view).deltas();
    match core.timelines().verdicts(pc).paths().judge_right(&reading, crate::apply::validity::request_part(p, j)) {
        Some(r) => Grade::of(r.admin, r.write),
        None => Grade::default(),
    }
}

/// Request `pc`'s grades on the aspects it names (`named_aspects`), in their order.
pub(crate) fn grades(core: &State, p: &Header, pc: &CommitId) -> Vec<Grade> {
    named_aspects(p).iter().map(|(t, ak)| grade(core, p, pc, t, ak)).collect()
}

/// `holds_right` over the delta `a` describes: its grade on the delta's aspect gives it, by
/// author where the delta's purge author is on the request's path (a snapshot's: its own author).
fn right_holds(core: &State, p: &Header, pc: &CommitId, a: &Right) -> bool {
    grade(core, p, pc, &a.tid, &a.ak).gives(a.by, || {
        if p.kind.is_compaction() {
            return a.purge_author == p.author;
        }
        crate::apply::validity::chain(p, &view_of(core, p, pc), &a.tid).is_some_and(|c| c.contains(&a.purge_author))
    })
}

/// The writer's check of its own request `pc` (header `p`), built but not applied: each item that
/// names held deltas must drop one of them by `holds_right`, as a receiver judges it, or the
/// request is refused (`Permission` on the item's thing). An item naming none held is written: a
/// request naming a delta that arrives later is honored then.
pub(crate) fn check_request(core: &Core, p: &Header, pc: &CommitId) -> Result<()> {
    for item in p.purge.iter() {
        // a purge that expires reaches only deltas expiring no later: one naming a held delta
        // beyond it is refused, never written to drop less than it says (no request names a
        // snapshot, `names`)
        if let Some(e) = p.expires {
            for c in named_by(core, item, p.ts) {
                let Some(m) = core.ix.commits.get(&c).filter(|m| m.header.kind.has_own_writes() && m.aspect(item.tid(), item.ak()).is_some()) else { continue };
                let Some(a) = m.aspect(item.tid(), item.ak()).and_then(|ai| m.header.aspects.get(ai)) else { continue };
                if stamped_before(p.ts, item.ak(), m.header.ts) && reaches(item, &Target::of(&m.header, a, &c)) && m.header.expires.is_none_or(|x| x > e) {
                    return Err(Error::Clash(format!("a purge in a commit that expires reaches only commits expiring no later, and {c:?} on {} {} expires later or never. Write the purge as a commit of its own", item.tid(), item.ak())));
                }
            }
            // a forgotten commit's name, as its header
            if core.forgotten_on(item.tid(), item.ak()).iter().any(|t| stamped_before(p.ts, item.ak(), t.ts) && reaches(item, t) && t.expires.is_none_or(|x| x > e)) {
                return Err(Error::Clash(format!("a purge in a commit that expires reaches only commits expiring no later, and a forgotten commit on {} {} expires later or never. Write the purge as a commit of its own", item.tid(), item.ak())));
            }
        }
        // the right once per class and purge author, as `apply_request` judges it; `names` skips
        // snapshots, so whether one is held (a compaction, a purge's re-snapshot) never decides
        let mut rights: BTreeMap<(u64, Tid), bool> = BTreeMap::new();
        for c in named_by(core, item, p.ts) {
            let Some((m, ai)) = core.ix.commits.get(&c).and_then(|m| Some((m, m.aspect(item.tid(), item.ak())?))) else { continue };
            let Some(a) = m.header.aspects.get(ai).filter(|a| names(p, a, &m.header, &c)) else { continue };
            let author = m.view.purge_author;
            if *rights.entry((a.purge_by as u64, author)).or_insert_with(|| holds_right(core, p, pc, a, &m.header)) {
                break;
            }
        }
        // a commit forgotten here whose copies a held snapshot carries: judged by its name, as by
        // its header (`names`)
        for t in core.forgotten_on(item.tid(), item.ak()).into_iter().filter(|t| reaches(item, t) && names_t(p, t)) {
            rights.entry((t.by as u64, t.purge_author)).or_insert_with(|| holds_right_t(core, p, pc, &t));
        }
        if !rights.is_empty() && !rights.values().any(|r| *r) {
            return Err(Error::Permission { tid: *item.tid(), needs: osis_base::Role::Admin });
        }
    }
    Ok(())
}

/// Whether request `pc` (header `p`) drops delta `a` of commit `c` (header `ch`).
pub(crate) fn stands(core: &State, p: &Header, pc: &CommitId, a: &AspectEntry, ch: &Header, c: &CommitId) -> bool {
    names(p, a, ch, c) && holds_right(core, p, pc, a, ch)
}

/// Whether a request with header `p` is signed by ones that could ever hold the right over delta
/// `a` of a commit with header `ch`: `holds_right` with roles of any validity at any time, so held
/// inputs only widen it.
fn authors_could(core: &crate::engine::State, p: &Header, a: &Right) -> bool {
    let (held, by, purge_author) = (&core.ix.held, a.by, a.purge_author);
    let could = |who: &Tid| {
        held.ever_admins(&a.tid).contains(who)
            || (by.writer() && held.ever_writers(&a.tid).contains(who))
            || (by.author() && (*who == purge_author || held.ever_writers(&purge_author).contains(who)) && held.ever_writers(&a.tid).contains(&purge_author))
    };
    let p_author = p.purge_author();
    could(&p.author) && (p_author == p.author || could(&p_author))
}

/// Whether a request with header `p` names delta `a` of commit `c` (header `ch`), signed by ones
/// that could ever hold the right.
fn could_stand(core: &crate::engine::State, p: &Header, a: &AspectEntry, ch: &Header, c: &CommitId) -> bool {
    let purge_author = ch.purge_author();
    names(p, a, ch, c) && authors_could(core, p, &Right { tid: a.tid, ak: a.ak.clone(), by: a.purge_by, purge_author })
}

/// Whether snapshot `s` may stand for body `(tid, ak)` of `c`: its purge author holds the right over it
/// (`holds_right`; spec/history.md §2). Without it the snapshot still carries the body's live
/// writes and leaves it may-hold, but no node drops it for this snapshot. Either class (a memory
/// delta's purge-by is `writer`).
pub(crate) fn snapshot_right(core: &State, s: &CommitId, c: &CommitId, tid: &Tid, ak: &Ak) -> bool {
    let (Some(sm), Some(m)) = (core.ix.commits.get(s), core.ix.commits.get(c)) else { return false };
    let Some(a) = m.aspect(tid, ak).and_then(|ai| m.header.aspects.get(ai)) else { return false };
    holds_right(core, &sm.header, s, a, &m.header)
}

/// Whether held commit `id` keeps a blob under a unit whose things `on` says, for good (spec/history.md
/// §8, a lasting header): a permanent delta of it on such a thing is dropped, or its purge request
/// dropped one there (`purge_one` notes it: a new node needs the request to hold a copy of the
/// delta that comes back as purged). Noted, not walked: a writer's aspect-wide request naming nothing it may purge
/// would walk the aspect on every pass.
pub(crate) fn lasting(tx: &mut Tx<'_>, id: &CommitId, on: &dyn Fn(&Core, &Tid) -> bool) -> Result<bool> {
    let Some(m) = tx.core.ix.commits.get(id).cloned() else { return Ok(false) };
    if lasting_part(tx.core, &m, on) {
        return Ok(true);
    }
    if !m.view.purges {
        return Ok(false);
    }
    for item in &m.header.purge {
        if on(tx.core, item.tid()) && tx.txn.get_local(&records::named_permanent_key(id, item.tid()))?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a permanent delta of `m` on a thing `on` says is dropped, or stripped, other than as
/// invalid (an invalid delta shows nothing, spec/validity.md §4 A delta's writes count while it
/// is valid): `lasting` but for its request.
pub(crate) fn lasting_part(core: &Core, m: &crate::engine::Meta, on: &dyn Fn(&Core, &Tid) -> bool) -> bool {
    m.header.aspects.iter().enumerate().any(|(ai, a)| (m.stripped(ai) || (m.is_dropped(ai) && !m.dropped_invalid(ai))) && on(core, &a.tid) && super::history::permanent(core, &m.header, a))
}

/// Whether request `pc` (header `p`) holds the right over no delta it could name, by the role
/// timeline now (spec/history.md §2: an invalid request purges nothing): for each item, no
/// purge-by class and no delta purge author gives it, the widest class (`writer`, every member) over
/// each purge author the author could write (`Held::reach`) that could write the item's thing
/// (`Held::upstream`). Forgetting such a request changes no read (`Engine::forgettable`); a
/// re-grant giving it the right back brings it again as any forgotten commit.
pub(crate) fn drops_nothing(core: &Core, pc: &CommitId, p: &Header) -> bool {
    let reach = core.ix.held.reach(&BTreeSet::from([p.author]));
    p.purge.iter().all(|item| {
        let up = core.ix.held.upstream(&BTreeSet::from([*item.tid()]));
        std::iter::once(&p.author).chain(reach.intersection(&up)).all(|purge_author| !right_holds(core, p, pc, &Right { tid: *item.tid(), ak: item.ak().clone(), by: osis_base::PurgeBy::Writer, purge_author: *purge_author }))
    })
}

/// The requests in a list record: their IDs back to back.
fn request_ids(b: &[u8]) -> Result<Vec<CommitId>> {
    let mut r = Rd::new(b);
    let mut out = Vec::new();
    while !r.is_empty() {
        out.push(CommitId(r.arr()?));
    }
    Ok(out)
}

/// Adds request `pc` to the list at `key`: a durable row, as every request is.
fn note_request(tx: &mut Tx<'_>, key: &[u8], pc: &CommitId) -> Result<()> {
    let mut b = tx.txn.get_local(key)?.unwrap_or_default();
    if b.chunks(32).any(|x| x == pc.0) {
        return Ok(());
    }
    b.extend_from_slice(&pc.0);
    tx.txn.put_local_in(key, &b, Shred::No, false)?;
    Ok(())
}

/// The held requests that may name delta `a` of commit `c` (header `ch`): those naming it and those with an item
/// on more than one delta. Delete-for-everyone at scale: a request by name costs other deltas
/// nothing.
fn requests_on<R: crate::engine::reads::Reads + ?Sized>(j: &mut R, a: &AspectEntry, ch: &Header, c: &CommitId) -> Result<Vec<Request>> {
    let mut ids = Vec::new();
    for key in [records::aspect_key(records::PURGES, &a.tid, &a.ak), records::purges_named_key(&a.tid, &a.ak, ch.ts, &ch.form.own_source(ch.author, *c))] {
        if let Some(b) = j.local(&key)? {
            ids.extend(request_ids(&b)?);
        }
    }
    Ok(ids.into_iter().filter_map(|pc| Some((pc, j.st().ix.commits.get(&pc)?.header.clone()))).collect())
}

/// Whether a held request that could ever stand names delta `ai` of `c`, stamped before `at`: a
/// snapshot stamped `at` may then be written with its writes gone, carrying none of them (spec/crdt.md
/// §4.7) though its tables count them applied (§8), so the tables alone never cover it
/// (spec/history.md §5 Covered). A writer holding the request stamps after it.
pub(crate) fn named_before<R: crate::engine::reads::Reads + ?Sized>(tx: &mut R, c: &CommitId, ai: usize, at: Ts) -> Result<bool> {
    let Some(h) = tx.st().ix.commits.get(c).map(|m| m.header.clone()) else { return Ok(false) };
    let Some(a) = h.aspects.get(ai) else { return Ok(false) };
    Ok(requests_on(tx, a, &h, c)?.iter().any(|(_, p)| p.ts < at && could_stand(tx.st(), p, a, &h, c)))
}

/// Every held request with an item on `(tid, ak)`, by name or not, each once.
fn aspect_requests(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) -> Result<Vec<CommitId>> {
    let mut out = match tx.txn.get_local(&records::aspect_key(records::PURGES, tid, ak))? {
        Some(b) => request_ids(&b)?,
        None => Vec::new(),
    };
    let lists = tx.scan_rows(&records::aspect_key(records::PURGES_NAMED, tid, ak), |_, v| Ok(v))?;
    for l in lists {
        out.extend(request_ids(&l)?);
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// The held commits on `item`'s aspect it may name, for a request stamped `at`, off the views
/// (`names` decides).
fn named_by(core: &Core, item: &PurgeItem, at: Ts) -> Vec<CommitId> {
    if let PurgeItem::Commit { tid, ak, ts, src } = item {
        return super::snapshot::held_by_stamp(core, tid, ak, *ts, src).into_iter().map(|x| x.0).collect();
    }
    let held = core.ix.by_aspect.get(&(*item.tid(), item.ak().clone())).into_iter().flatten();
    let by = |c: &CommitId| match item {
        PurgeItem::Author { author, .. } => core.ix.commits.get(c).is_some_and(|m| m.view.purge_author == *author),
        _ => true,
    };
    held.take_while(|x| stamped_before(at, item.ak(), x.0)).map(|x| x.1).filter(by).collect()
}

/// The earliest held request by `(ts, ID)` that purges delta `ai` of commit `c`, what a history
/// read shows as purged.
pub(crate) fn purged_by(j: &mut Judge<'_, '_>, ch: &Header, c: &CommitId, ai: usize) -> Result<Option<CommitId>> {
    let Some(a) = ch.aspects.get(ai) else { return Ok(None) };
    let requests = requests_on(j, a, ch, c)?;
    Ok(requests.iter().filter(|(pc, p)| stands(j.st(), p, pc, a, ch, c)).min_by_key(|(pc, p)| (p.ts, *pc)).map(|x| x.0))
}

/// The held purge requests whose right may rest on `node` standing on `things`: signed by it or a
/// possible writer of it (the right by author runs author, purge author, thing), on one of `things` or on
/// a thing one of them may write. A role elsewhere on the path may stay, so the class falling on the
/// request's own thing does not say. Listing one more costs its bytes only.
pub(crate) fn requests_resting_on(core: &Core, node: &Tid, things: &BTreeSet<Tid>) -> Vec<CommitId> {
    let writers = core.ix.held.ever_writers(node);
    let mut reach: BTreeMap<Tid, bool> = BTreeMap::new();
    let mut out = Vec::new();
    for (pc, m) in core.ix.commits.iter().filter(|(_, m)| m.view.purges) {
        let purge_author = m.view.purge_author;
        if !(m.view.author == *node || purge_author == *node || writers.contains(&m.view.author) || writers.contains(&purge_author)) {
            continue;
        }
        let on = |t: &Tid| *reach.entry(*t).or_insert_with(|| things.contains(t) || !core.ix.held.ever_writers(t).is_disjoint(things));
        if m.header.purge.iter().map(|i| *i.tid()).collect::<BTreeSet<_>>().iter().any(on) {
            out.push(*pc);
        }
    }
    out
}

/// Is aspect `ai` of commit `c` (not applied yet) already purged by a held request?
pub(crate) fn known_purged(j: &mut Judge<'_, '_>, ch: &Header, c: &CommitId, ai: usize) -> Result<bool> {
    Ok(purged_by(j, ch, c, ai)?.is_some())
}

/// The rights table's place in the fixed order: with validity, whose flags a compaction
/// snapshot's grade reads, its acts after validity's in each pass (`validity::rejudge_all`).
pub(crate) const STRATUM: u8 = crate::apply::validity::STRATUM;

/// The rights table (`Tables::rights`): each held commit's grades on the aspects its purge items
/// name (`grades`; none for a commit naming none). The held state its acts keep is the grades
/// each request's purges were last judged by (`Meta::rights`, persisted with its validity), so an
/// open finds them as they were and acts on no right that did not move.
pub(crate) type Rights = osis_base::memo::Verdicts<CommitId, Vec<Grade>>;

/// A new rights table, its subjects the held commits.
pub(crate) fn rights_table(commits: &crate::engine::Commits) -> Rights {
    osis_base::memo::Verdicts::new("purge rights", STRATUM, commits.feed(), commits.removals())
}

/// Held commit `id`'s grades (`grades`): its header, the indexes its reading reads and the
/// walk's verdicts on it, each stamped.
fn judge_rights(st: &State, id: &CommitId) -> Vec<Grade> {
    let Some(m) = st.ix.commits.get(id).filter(|m| m.view.purges) else { return Vec::new() };
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("purge rights: judged", 1);
    grades(st, &m.header, id)
}

/// Brings each held request's purges into line with its grades: where one moved on an aspect
/// (or was never judged here), that aspect's purges are judged again (`rejudge_purges`), each
/// once, and the grades noted as acted on. `act` false (an open rebuilding its index, whose
/// purges are as the commit records keep them) notes them alone.
pub(crate) fn settle_rights(tx: &mut Tx<'_>, act: bool, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    let Some(mut t) = tx.core.tables.rights.take() else { return Ok(()) };
    let due = t.due(tx, |tx, k| tx.core.ix.commits.contains_key(k), |tx, k| judge_rights(Judge::of(tx).st(), k), |tx, k, v| tx.core.ix.commits.get(k).is_none_or(|m| m.rights() == v.as_slice()));
    let news: Vec<(CommitId, Vec<Grade>)> = due.into_iter().filter_map(|id| Some((id, t.verdict(&id)?))).collect();
    tx.core.tables.rights = Some(t);
    let mut aspects: BTreeSet<(Tid, Ak)> = BTreeSet::new();
    for (pc, now) in news {
        let Some(m) = tx.core.ix.commits.get(&pc) else { continue };
        let was = m.rights();
        aspects.extend(named_aspects(&m.header).into_iter().enumerate().filter(|(i, _)| was.get(*i) != now.get(*i)).map(|x| x.1));
        tx.core.ix.commits.update(&pc, |m| m.set_rights(now));
    }
    if act {
        osis_base::costs::count("purge rights: aspects judged again", aspects.len() as u64);
        for (tid, ak) in aspects {
            rejudge_purges(tx, &tid, &ak, changed)?;
        }
    }
    Ok(())
}

/// Judges again the purges of each aspect of `t` a held request names (`rejudge_purges`): a
/// destruction of `t` fell, whose drops cleared its gone lists (`destroy::destroy_thing`), so what
/// a request still drops there is gone again rather than fetched back.
pub(crate) fn rejudge_thing(tx: &mut Tx<'_>, t: &Tid, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    let mut aspects = BTreeSet::new();
    tx.scan(&[records::PURGES, t.as_bytes()].concat(), |k, _| {
        let ak = k.get(2..).and_then(|b| std::str::from_utf8(b).ok()).and_then(|a| Ak::new(a).ok()).ok_or(Error::Corrupt("purge key"))?;
        aspects.insert(ak);
        Ok(())
    })?;
    // by name: the key goes on with the named commit's ID
    tx.scan(&[records::PURGES_NAMED, t.as_bytes()].concat(), |k, _| {
        let ak = k.get(2..k.len().saturating_sub(records::STAMP_KEY)).and_then(|b| std::str::from_utf8(b).ok()).and_then(|a| Ak::new(a).ok()).ok_or(Error::Corrupt("purge key"))?;
        aspects.insert(ak);
        Ok(())
    })?;
    for ak in aspects {
        rejudge_purges(tx, t, &ak, changed)?;
    }
    Ok(())
}

/// The held requests with an item on one aspect, asked per delta in one walk of it. Those by name
/// wait under the commit they name. For the others, a request's right is the same for every delta
/// of one class and purge author, and of those reaching that purge author the newest standing reaches every delta
/// any of them does. So a walk costs the aspect's length, plus the requests per class and purge author
/// met, whatever their number.
struct AspectRequests {
    /// By the stamp they name.
    named: BTreeMap<(Ts, osis_crdt::Source), Vec<Request>>,
    wide: Vec<(CommitId, PurgeItem, Arc<Header>)>,
    /// Per class and purge author: the newest standing request of `wide`, its `ts` and ID.
    newest: BTreeMap<(u64, Tid), Option<(Ts, CommitId)>>,
}

impl AspectRequests {
    fn load(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) -> Result<AspectRequests> {
        let mut out = AspectRequests { named: BTreeMap::new(), wide: Vec::new(), newest: BTreeMap::new() };
        for pc in aspect_requests(tx, tid, ak)? {
            let Some(p) = tx.core.ix.commits.get(&pc).map(|m| m.header.clone()) else { continue };
            for item in p.purge.iter().filter(|i| i.tid() == tid && i.ak() == ak) {
                match item {
                    PurgeItem::Commit { ts, src, .. } => out.named.entry((*ts, src.clone())).or_default().push((pc, p.clone())),
                    _ => out.wide.push((pc, item.clone(), p.clone())),
                }
            }
        }
        Ok(out)
    }

    fn is_empty(&self) -> bool {
        self.named.is_empty() && self.wide.is_empty()
    }

    /// The commits on `(tid, ak)` these may name: with one not by name, all of them.
    fn may_name(&self, core: &Core, tid: &Tid, ak: &Ak) -> Vec<CommitId> {
        if self.wide.is_empty() {
            return self.named.keys().flat_map(|(ts, src)| super::snapshot::held_by_stamp(core, tid, ak, *ts, src)).map(|x| x.0).collect();
        }
        core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().map(|x| x.1).collect()
    }

    /// A request of these that drops delta `a` of commit `c` (header `ch`).
    fn standing(&mut self, core: &Core, a: &AspectEntry, ch: &Header, c: &CommitId) -> Option<CommitId> {
        self.standing_t(core, &Target::of(ch, a, c))
    }

    /// `standing` over delta `t`.
    fn standing_t(&mut self, core: &Core, t: &Target) -> Option<CommitId> {
        let by_name = self.named.get(&(t.ts, t.src.clone())).into_iter().flatten().find(|(pc, p)| stamped_before(p.ts, &t.ak, t.ts) && holds_right_t(core, p, pc, t));
        if let Some((pc, _)) = by_name {
            return Some(*pc);
        }
        let purge_author = t.purge_author;
        let wide = &self.wide;
        let newest = self.newest.entry((t.by as u64, purge_author)).or_insert_with(|| {
            let on = wide.iter().filter(|x| !matches!(&x.1, PurgeItem::Author { author: of, .. } if *of != purge_author));
            on.filter(|x| holds_right_t(core, &x.2, &x.0, t)).map(|x| (x.2.ts, x.0)).max()
        });
        newest.filter(|n| stamped_before(n.0, &t.ak, t.ts)).map(|n| n.1)
    }
}

/// Judges the held purge requests on `(tid, ak)` again (spec/history.md §8 Falling): a part one now
/// drops is purged as on arrival; one gone for a purge that none drops any more
/// counts as never received from here on: off the gone list, its leftover set aside
/// (`unstrip`) and its writes gone from the state until a copy comes (sync fetches it; a holder
/// logs it). A body stripped for carrying others' values stays held
/// as its leftover (spec/history.md §8 Falling); no request names a snapshot (`names`). Cost: the aspect's requests
/// and what they name, its snapshots' views, and with an aspect-wide request a walk of its parts, as
/// `validity::rejudge_once` walks them (`scale::purge_rejudge_is_linear_in_requests`).
/// Memory class alike: a memory part's leftover is set aside in memory, and the commit stays known
/// until a copy comes (`unstrip`, `Missing::ToFetch`).
pub(crate) fn rejudge_purges(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    let mut requests = AspectRequests::load(tx, tid, ak)?;
    if requests.is_empty() {
        return Ok(());
    }
    let now = tx.now().0;
    let core = &*tx.core;
    // with no aspect-wide request only the named parts can flip, so a role change costs the
    // aspect's requests, not its length
    let parts = requests.may_name(core, tid, ak);
    let parts: BTreeSet<(Ts, CommitId)> = parts.into_iter().filter_map(|c| Some((core.ix.commits.get(&c)?.view.ts, c))).collect();
    // `quiet`: parts with writes no standing request takes
    let (mut rise, mut quiet, mut back) = (Vec::new(), Vec::new(), Vec::new());
    for (_, c) in parts {
        let Some(m) = core.ix.commits.get(&c) else { continue };
        let Some(ai) = m.aspect(tid, ak) else { continue };
        let Some(a) = m.header.aspects.get(ai) else { continue };
        // past its expiry, or a signal's past its keep bound, it goes whatever the requests say
        if m.header.expires.is_some_and(|t| t <= now) || super::past_signal_bound(core, &m.header, ai, now) {
            continue;
        }
        // no request names a snapshot (`names`)
        if writes_of(&m.header, &c, ai).is_empty() {
            continue;
        }
        match requests.standing(core, a, &m.header, &c) {
            Some(pc) if gone_of(core, &m.header, &c, ai).is_empty() => rise.push((pc, c, ai)),
            Some(_) => {}
            None => quiet.push((c, ai)),
        }
    }
    let mut purged = BTreeSet::new();
    for (pc, c, ai) in rise {
        purge_one(tx, &pc, &c, ai, &mut purged)?;
    }
    rejudge_carried(tx, tid, ak, &mut purged)?;
    purged_changed(tx, purged, changed);
    let mut leaving = Vec::new();
    for (c, ai) in quiet {
        let Some(m) = tx.core.ix.commits.get(&c) else { continue };
        let going = gone_of(tx.core, &m.header, &c, ai);
        if going.is_empty() {
            continue;
        }
        // dropped as covered it stays so: its cover's copies are its writes while one carries it
        if m.stripped(ai) || m.missing(ai) || m.dropped(ai).is_some_and(|d| !d.as_cover()) {
            back.push((c, ai));
        }
        leaving.extend(going);
    }
    if leaving.is_empty() && back.is_empty() {
        return Ok(());
    }
    // a body stripped for carrying others' writes (a snapshot; a delta carrying a copy) stays held
    // as its leftover: its copies of the writes coming back stay removed, so a whole copy brings
    // them back wherever one joins (spec/crdt.md §4.7 Gone writes), and every other write it carries stays
    off_gone(tx, tid, ak, &leaving);
    for (c, ai) in back {
        let Some(m) = tx.core.ix.commits.get(&c) else { continue };
        // a dropped one is judged again by its drop verdict, which reads the gone list (`drops`)
        if m.stripped(ai) {
            // never received until a copy comes; its leftover set aside for a rise before one
            unstrip(tx, &c, ai, true)?;
        }
    }
    if leaving.is_empty() {
        return Ok(());
    }
    crate::apply::rebuild(tx, tid, ak)?;
    changed.insert((*tid, ak.clone()));
    Ok(())
}

/// One commit this node holds no header of, as the held valid snapshots of its aspect carrying
/// writes of it state it: the class and purge author each states (`snapshot::stated`), the counters of
/// its writes there.
#[derive(Default)]
struct Carried {
    stated: Vec<(osis_base::PurgeBy, Tid)>,
    ctrs: BTreeSet<u64>,
}

/// The copies the held valid snapshots of `(tid, ak)` carry of commits this node holds no header
/// of (forgotten under their author's cover, or never received), judged by those snapshots'
/// `Facts` and the copies' stamps (spec/history.md §8 Purge, spec/crdt.md §8): where a held
/// request names one and holds the right over it by every fact a held snapshot states for it,
/// its copies' writes are gone (`Owned::Dots`, the only such entries on a list: a held
/// delta's writes go on by its own range). Judged whole again on each call, so one no request
/// takes any more leaves the list, its carriers kept as their leftovers as on any fall
/// (`rejudge_purges`). Where it lists copies the state held (`state_holds_any`), a writer owes a
/// re-snapshot (`resnapshots::owe`). Cost: the aspect's requests and its held snapshots, read
/// whole, and where it lists more the state, piece by piece up to the first copy held; a lookup
/// alone where it holds no snapshot and lists no such copy, or has no request.
pub(crate) fn rejudge_carried(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    let k = (*tid, ak.clone());
    let had: Vec<Owned> = tx.core.ix.gone.get(&k).into_iter().flatten().filter(|o| matches!(o, Owned::Dots { .. })).cloned().collect();
    // no snapshot, nothing carried: the aspect's requests are not read (a signal's, say)
    let mut snaps: Vec<CommitId> = tx.core.held_snapshots(&k).map(|x| x.1).collect();
    if snaps.is_empty() && had.is_empty() {
        return Ok(());
    }
    let mut requests = AspectRequests::load(tx, tid, ak)?;
    if requests.is_empty() {
        if had.is_empty() {
            return Ok(());
        }
        snaps.clear();
    }
    let mut carried: BTreeMap<(Ts, osis_crdt::Source), Carried> = BTreeMap::new();
    for s in snaps {
        let Some(sai) = super::held_part(tx.core, &s, tid, ak) else { continue };
        if !crate::apply::copies::snapshot_valid(tx.core, &s, tid, ak) {
            continue;
        }
        let mut writes = Vec::new();
        let gives = crate::apply::each_held_piece(tx, &s, sai, &mut |_, f| {
            writes.extend(f.writes());
            Ok(())
        })?;
        let Some(Some((_, absorbed, facts))) = gives else { continue };
        let mut seen = BTreeSet::new();
        for (d, ts) in writes {
            let Some(ts) = ts else { continue };
            let k = (ts, osis_crdt::fact_source(&d.src));
            let e = carried.entry(k.clone()).or_default();
            e.ctrs.insert(d.ctr);
            // each snapshot's purge author is its own word (its fact, else the author it names): a
            // snapshot naming no author states nothing of the commit
            if seen.insert(k.clone())
                && let Some(x) = super::snapshot::stated(&facts, &|c| absorbed.iter().find(|a| a.0 == *c).map(|a| a.1), &k).map(|x| (x.0, x.1))
                && !e.stated.contains(&x)
            {
                e.stated.push(x);
            }
        }
    }
    let mut want = Vec::new();
    for ((ts, src), c) in carried {
        if !super::snapshot::held_by_stamp(tx.core, tid, ak, ts, &src).is_empty() {
            continue;
        }
        let core = &*tx.core;
        // a commit forgotten here is judged by its name (its header's facts), not the snapshots' word
        let named = core.forgotten_by_stamp(tid, ak, ts, &src);
        let stands = match named.is_empty() {
            false => named.iter().all(|t| requests.standing_t(core, t).is_some()),
            true => !c.stated.is_empty() && c.stated.iter().all(|(by, purge_author)| requests.standing_t(core, &Target::carried(*tid, ak.clone(), ts, src.clone(), *by, *purge_author)).is_some()),
        };
        if stands {
            want.push(Owned::Dots { src, ctrs: c.ctrs.into_iter().collect() });
        }
    }
    want.sort();
    if want == had {
        return Ok(());
    }
    let gone: Vec<Owned> = had.iter().filter(|o| !want.contains(o)).cloned().collect();
    let new: Vec<Owned> = want.iter().filter(|o| !had.contains(o)).cloned().collect();
    let brings = crate::apply::state_holds_any(tx, tid, ak, None, &new)?;
    off_gone(tx, tid, ak, &gone);
    if list_gone(tx, tid, ak, &new) && brings {
        super::resnapshots::owe(tx, tid, ak, BTreeSet::new(), false)?;
    }
    crate::apply::rebuild(tx, tid, ak)?;
    changed.insert(k);
    Ok(())
}

/// Applies request `pc` to held delta `(c, ai)` if it stands: its writes go, its body and
/// every held body carrying them are held as their leftovers (node-sync re-snapshots where no
/// covering snapshot is left, spec/history.md §8, `apply_request`). Whether it stood.
pub(super) fn purge_one(tx: &mut Tx<'_>, pc: &CommitId, c: &CommitId, ai: usize, changed: &mut BTreeSet<(Tid, Ak)>) -> Result<bool> {
    let (Some(p), Some(m)) = (tx.core.ix.commits.get(pc), tx.core.ix.commits.get(c)) else { return Ok(false) };
    let Some(a) = m.header.aspects.get(ai) else { return Ok(false) };
    if !stands(tx.core, &p.header, pc, a, &m.header, c) {
        return Ok(false);
    }
    let m = m.clone();
    let Some(a) = m.header.aspects.get(ai).cloned() else { return Ok(false) };
    // the part may have gone already, for another reason: its entry now reads purged
    tx.core.commits_named(a.tid, a.ak.clone(), *c);
    // a lasting header from now on (`lasting`), whichever came first (spec/history.md §8)
    if super::history::permanent(tx.core, &m.header, &a) {
        tx.txn.put_local_in(&records::named_permanent_key(pc, &a.tid), &[], Shred::No, false)?;
    }
    // every held body carrying the purged values, snapshots included, is stripped of them by the
    // rebuild this runs (`apply::rebuild`, spec/history.md §8)
    hold_gone(tx, c, ai, true, changed)?;
    // one dropped as covered, its blobs keeping it, has them as local copies: they drop it too
    // (spec/history.md §8 Dropping a body), for good (`Dropped::strips`)
    if let Some(m) = tx.core.ix.commits.get(c).filter(|m| m.dropped(ai).is_some_and(|d| d.as_cover() && !d.strips)) {
        let mut m = m.clone();
        if let Some(d) = m.dropped_mut(ai) {
            d.strips = true;
        }
        tx.core.touch();
        tx.put_meta_record(c, m)?;
    }
    Ok(true)
}

/// Request `id` (header `h`) just applied: against the held deltas it names, then on the lists later
/// ones find it by. Each named aspect where it may bring something back here (it stood on a named
/// delta that `may_bring_back`) goes to node-sync with the named bodies it dropped that were
/// applied here before (`resnapshots::owe`): a writer re-snapshots unless a snapshot the purge left
/// whole covers them all (spec/history.md §8 Purge). A refused or no-op request (one standing
/// only on deltas no write of which the state holds) changes nothing, so it asks for no snapshot.
pub(super) fn apply_request(tx: &mut Tx<'_>, id: &CommitId, h: &Header, purged: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    for item in h.purge.iter() {
        // one that is not by name asks of every delta: the right once per class and purge author, so a
        // request with none costs a look per delta
        let mut rights: BTreeMap<(u64, Tid), bool> = BTreeMap::new();
        let (mut held, mut stood) = (BTreeSet::new(), false);
        for c in named_by(tx.core, item, h.ts) {
            let core = &*tx.core;
            let Some((m, ai)) = core.ix.commits.get(&c).and_then(|m| Some((m, m.aspect(item.tid(), item.ak())?))) else { continue };
            let Some(a) = m.header.aspects.get(ai) else { continue };
            // applied here: held, or dropped as covered (its writes in the state through its cover)
            let applied = m.view.kind.has_own_writes() && (!m.body_gone(ai) || m.dropped(ai).is_some_and(|d| d.as_cover()));
            if !(matches!(item, PurgeItem::Commit { .. }) || *rights.entry((a.purge_by as u64, m.view.purge_author)).or_insert_with(|| holds_right(core, h, id, a, &m.header))) {
                continue;
            }
            let brings = may_bring_back(tx, &c, ai)?;
            if purge_one(tx, id, &c, ai, purged)? {
                stood |= brings;
                if applied {
                    held.insert(c);
                }
            }
        }
        if stood {
            super::resnapshots::owe(tx, item.tid(), item.ak(), held, false)?;
        }
    }
    // the copies of commits not held here (`rejudge_carried`), once per named aspect
    let aspects: BTreeSet<(Tid, Ak)> = h.purge.iter().map(|i| (*i.tid(), i.ak().clone())).collect();
    for (tid, ak) in aspects {
        rejudge_carried(tx, &tid, &ak, purged)?;
    }
    Ok(())
}

/// Whether purging delta `ai` of held commit `c` may bring back here what it replaced, so a writer
/// owes a re-snapshot (spec/history.md §8 Purge): the state holds a write of it (a live write), or
/// its part was never received here, so what it holds is unknown. A delta whose every write is
/// dead, or dropped with no cover carrying any, replaced nothing that its superseders do not
/// replace too: purging it changes no read at any node, as at one that forgot it (its header
/// and name gone, refusing the purge).
fn may_bring_back(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<bool> {
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(false) };
    let Some(a) = m.header.aspects.get(ai) else { return Ok(false) };
    if m.missing(ai) {
        return Ok(true);
    }
    let (tid, ak, own, holds) = (a.tid, a.ak.clone(), writes_of(&m.header, c, ai), m.holds(ai));
    // a held body says where its writes sit; one dropped as covered has them in its covers
    let body = if holds { super::held_body(tx, c, ai)?.0 } else { None };
    if holds && body.is_none() {
        return Ok(false);
    }
    crate::apply::state_holds_any(tx, &tid, &ak, body.as_ref(), &own)
}

/// The list a request item is noted on (`note_requests`): by the stamp it names, else by aspect.
fn request_key(item: &PurgeItem) -> Vec<u8> {
    match item {
        PurgeItem::Commit { tid, ak, ts, src } => records::purges_named_key(tid, ak, *ts, src),
        _ => records::aspect_key(records::PURGES, item.tid(), item.ak()),
    }
}

/// Notes request `id` (header `h`) on the lists later deltas find it by (`requests_on`), before
/// its commit's joins: a kill and the request naming the killed body in one commit purges it,
/// its leftover bare, so no cover drops it.
pub(crate) fn note_requests(tx: &mut Tx<'_>, id: &CommitId, h: &Header) -> Result<()> {
    for item in h.purge.iter() {
        let key = request_key(item);
        note_request(tx, &key, id)?;
    }
    Ok(())
}

/// Held requests already naming delta `ai` of `id` (header `h`), just applied. One standing on
/// it where it `may_bring_back` owes a re-snapshot as at its own apply (`apply_request`), with no
/// named body applied here before (this one never was), whichever came first.
pub(super) fn purge_arrived(tx: &mut Tx<'_>, id: &CommitId, h: &Header, ai: usize, purged: &mut BTreeSet<(Tid, Ak)>) -> Result<()> {
    let Some(a) = h.aspects.get(ai) else { return Ok(()) };
    let requests = requests_on(&mut Judge::of(tx), a, h, id)?;
    if requests.is_empty() {
        return Ok(());
    }
    let brings = may_bring_back(tx, id, ai)?;
    let mut stood = false;
    for (pc, _) in requests {
        stood |= purge_one(tx, &pc, id, ai, purged)? && brings;
    }
    if stood {
        super::resnapshots::owe(tx, &a.tid, &a.ak, BTreeSet::new(), false)?;
    }
    Ok(())
}

impl Core {
    /// The purge item naming held commit `c`'s delta on `(tid, ak)` by its stamp
    /// (`PurgeItem::Commit`): its `ts` and own source, from its header, else from its name kept
    /// since it was forgotten (`names`). `None` when neither is held.
    pub(crate) fn purge_item(&self, c: &CommitId, tid: Tid, ak: Ak) -> Option<PurgeItem> {
        if let Some(m) = self.ix.commits.get(c) {
            let h = &m.header;
            return Some(PurgeItem::Commit { tid, ak, ts: h.ts, src: h.form.own_source(h.author, *c) });
        }
        let n = self.forgotten_name(c, &tid, &ak)?;
        Some(PurgeItem::Commit { ts: n.ts, src: n.src.clone(), tid, ak })
    }
}

impl Engine {
    /// `Core::purge_item`.
    pub fn purge_item(&self, c: &CommitId, tid: Tid, ak: Ak) -> Option<PurgeItem> {
        self.core.purge_item(c, tid, ak)
    }

    /// The held commits a held purge request drops a delta of on `(tid, ak)`, each with the earliest
    /// such request by `(ts, ID)` (spec/history.md §8). Costs a walk of the aspect's views, then its
    /// requests per dropped delta.
    pub fn purged_on(&mut self, tid: &Tid, ak: &Ak) -> Result<BTreeMap<CommitId, CommitId>> {
        let core = &self.core;
        let dropped: Vec<CommitId> = core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().map(|x| x.1).filter(|c| core.ix.commits.get(c).is_some_and(|m| m.aspect(tid, ak).is_some_and(|ai| m.body_gone(ai)))).collect();
        self.read(|tx| {
            let mut out = BTreeMap::new();
            for c in dropped {
                let Some((h, Some(ai))) = tx.core.ix.commits.get(&c).map(|m| (m.header.clone(), m.aspect(tid, ak))) else { continue };
                if let Some(by) = purged_by(&mut Judge::of(tx), &h, &c, ai)? {
                    out.insert(c, by);
                }
            }
            Ok(out)
        })
    }

    /// Whether request `pc` drops delta `(tid, ak)` of `c` as the node now judges it (spec/history.md
    /// §8 Purge), held or not.
    pub fn purge_stands(&self, pc: &CommitId, c: &CommitId, tid: &Tid, ak: &Ak) -> bool {
        let core = &self.core;
        let (Some(p), Some(m)) = (core.ix.commits.get(pc), core.ix.commits.get(c)) else { return false };
        let Some(a) = m.aspect(tid, ak).and_then(|ai| m.header.aspects.get(ai)) else { return false };
        stands(core, &p.header, pc, a, &m.header, c)
    }

    /// Whether a held request names a delta of `parts` of `c` and does not drop it, signed by one
    /// that could ever hold the right: a delete that took the body at a peer may be that request's,
    /// not its keep bounds' (spec/sync-judgement.md §4). A request no author ever had the right for took
    /// nothing: a plain writer's aspect-wide one must not reopen every delete on the aspect.
    pub fn named_by_a_fallen_purge(&mut self, c: &CommitId, parts: &[usize]) -> Result<bool> {
        let c = *c;
        self.read(|tx| {
            let Some(h) = tx.core.ix.commits.get(&c).map(|m| m.header.clone()) else { return Ok(false) };
            for ai in parts {
                let Some(a) = h.aspects.get(*ai) else { continue };
                let requests = requests_on(&mut Judge::of(tx), a, &h, &c)?;
                if requests.iter().any(|(pc, p)| could_stand(tx.core, p, a, &h, &c) && !holds_right(tx.core, p, pc, a, &h)) {
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }
}
