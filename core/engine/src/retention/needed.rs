//! What the node holds of a thing outside its node closure (spec/history.md §12 What a held thing
//! needs; `Holding`, the one rule a pass end and a release both judge by): its certificates alone (its
//! record and role parts) while something held needs it, never its content, whether or not it was ever in
//! the node closure; nothing once nothing does. So an actor's log (spec/sync-judgement.md §2 Logs) and a
//! released thing's record and role commits stay only while needed. `needs` says what needs it, `rooted`
//! what is kept for itself; everything else goes whole, as never received, when the pass that brought it
//! ends or its last need went (`settle`).
//!
//! When (spec/history.md §12 Judged at the end of the pass): each thing whose record is held is a key of
//! the needed table (`Table`, `judge`), its verdict whether the node holds more of it than `holding`
//! allows (`excess`) and, if so, whether its wait is over (`Waits::judged`, `Since`). An arrival waits
//! for every pass in flight as it came, so a parent's record arriving before what needs it in one pass
//! stays; with none in flight it is judged at once, as is a lost need. A release judges what it released,
//! and what each was named an actor on, in its own transaction (`Engine::released`, `Since::Now`).
//!
//! The judgement walks the needs up from the thing (`search`) and stops at the first rooted one, so it
//! costs O(1) while the thing is needed and the unrooted things reached when it is not, which go together:
//! needs may form cycles (actors granted on each other). Things holding only commits on them (no record
//! or wait) are no subjects.

use crate::engine::judge::Judge;
use crate::engine::maps::JMap;
use crate::engine::{Core, Engine, State, Tx};
use crate::error::Result;
use osis_base::memo::{self, Verdicts};
use osis_base::Tid;
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};

impl Engine {
    /// Sync's passes in flight now, by the place each began (`Engine::begin_pass`): a pass gone
    /// from them ended, complete or not. What arrived in a pass that ended and what lost a need
    /// while none is in flight, and that nothing held needs, goes (spec/history.md §12 What a held
    /// thing needs). At each pass's end this node's dial entry is written where missing
    /// (`refresh_dial`).
    pub fn passes_in_flight(&mut self, now: &BTreeSet<u64>) -> Result<()> {
        if self.core.flights.set(now) {
            self.pass_ended()?;
        }
        self.moved_between()
    }

    /// Opens a pass no sync status follows: its place. A caller bringing what belongs together
    /// in more than one step opens one first and closes it once all of it is in (`close_pass`):
    /// a read of a connection, a call taking something by hand. What arrives meanwhile is judged
    /// once it and every pass in flight as it came end (spec/history.md §12 Judged at the end of
    /// the pass).
    pub fn open_pass(&mut self) -> u64 {
        let p = self.begin_pass_now();
        self.core.flights.open(p);
        p
    }

    /// Closes pass `p` (`open_pass`): what it brought is judged.
    pub fn close_pass(&mut self, p: u64) -> Result<()> {
        if self.core.flights.close(p) {
            self.pass_ended()?;
        }
        self.moved_between()
    }

    /// A hand-delivering harness's pass ends and its next begins (`Flights::standing`): such a
    /// harness is always inside a pass of its own, so what it delivers between two calls is
    /// judged together at the second, as one sync pass's arrivals are.
    pub fn settle_needs(&mut self) -> Result<()> {
        let p = self.begin_pass_now();
        if self.core.flights.stand(p) {
            self.pass_ended()?;
        }
        self.moved_between()
    }

    fn pass_ended(&mut self) -> Result<()> {
        // this node's dial entry goes on the things it names that the pass brought. A write
        // refused there (a thing whose keys have not all arrived, a rotation due) waits for a
        // later pass's end: only a store failure fails this one
        match self.refresh_dial() {
            Err(e) if e.is_store() => return Err(e),
            _ => {}
        }
        // what waits on a thing brought in no pass in flight now counts as never received from
        // now (`Waits::brought`)
        let core = &mut self.core;
        let flights = &core.st.flights;
        let over: Vec<Tid> = memo::unrecorded(|| core.ix.needed.brought.iter().filter(|(_, p)| flights.over(&Since::At(**p))).map(|(t, _)| *t).collect());
        for t in over {
            core.ix.needed.brought.remove(&t);
        }
        Ok(())
    }
}

/// When a thing outside the node closure is judged (the module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    /// Released, named holder by a thing released, or arrived with no pass in flight: in this
    /// transaction.
    Now,
    /// Arrived or lost a need at pass place `p` (`Core::place`): once no pass begun at or before
    /// `p` is in flight.
    At(u64),
}

/// The passes in flight as the needed table reads them: the place each began at, sync's as it
/// last stated them (`Engine::passes_in_flight`) and those opened by hand (`Engine::open_pass`).
/// Set between transactions; memory only.
#[derive(Clone)]
pub(crate) struct Flights {
    at: memo::StampedSet<u64>,
    /// Of `at`, the passes opened by hand: no statement of sync's ends them.
    opened: BTreeSet<u64>,
    /// Of `at`, the pass standing until sync's first statement: the open's, at place 0 (what
    /// arrived before it came by a pass the open ended, so every held thing is judged then, as
    /// no open keeps what was leaving), or a hand-delivering harness's (`Engine::settle_needs`).
    standing: Option<u64>,
}

impl Default for Flights {
    fn default() -> Self {
        let mut at = memo::StampedSet::default();
        at.insert(OPEN);
        Flights { at, opened: BTreeSet::new(), standing: Some(OPEN) }
    }
}

/// The open's pass place (`Flights`): below every pass begun.
const OPEN: u64 = 0;

impl Flights {
    /// When a thing arriving now at pass place `place` is judged.
    pub(crate) fn since_arrival(&self, place: u64) -> Since {
        match self.at.is_empty() {
            true => Since::Now,
            false => Since::At(place),
        }
    }

    /// Whether no pass is in flight.
    pub(crate) fn none(&self) -> bool {
        self.at.is_empty()
    }

    /// Whether a wait `s` is over.
    pub(crate) fn over(&self, s: &Since) -> bool {
        match s {
            Since::Now => true,
            Since::At(p) => self.at.iter().next().is_none_or(|b| b > p),
        }
    }

    /// Sync's passes in flight are `now`: whether any ended.
    fn set(&mut self, now: &BTreeSet<u64>) -> bool {
        let gone: Vec<u64> = memo::unrecorded(|| self.at.iter().filter(|b| !now.contains(b) && !self.opened.contains(b)).copied().collect());
        for b in &gone {
            self.at.remove(b);
        }
        self.standing = self.standing.filter(|p| !gone.contains(p));
        for b in now {
            self.at.insert(*b);
        }
        !gone.is_empty()
    }

    /// Pass `p` opened by hand.
    fn open(&mut self, p: u64) {
        self.opened.insert(p);
        self.at.insert(p);
    }

    /// Pass `p` opened by hand closed: whether it was open.
    fn close(&mut self, p: u64) -> bool {
        self.opened.remove(&p) && self.at.remove(&p)
    }

    /// The standing pass ends and `p` stands: whether one was in flight.
    fn stand(&mut self, p: u64) -> bool {
        let ended = self.standing.replace(p).is_some_and(|q| self.at.remove(&q));
        self.at.insert(p);
        ended
    }
}

/// A thing's verdict (`judge`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fate {
    /// It holds no more than `holding` allows: no wait.
    Stays,
    /// It holds more, with no wait noted: a lost need, waiting from now.
    Unnoted,
    /// It holds more, its wait not over.
    Waits,
    /// It holds more, its wait over: what goes, goes (`go`).
    Goes,
    /// A read failed: judged again when what it read moves.
    Unjudged,
}

crate::engine::group::indexes! {
/// What waits on the end of the passes in flight.
pub struct Waits {
    /// Things outside the node closure waiting to be judged for what a held thing needs, each
    /// with when (`Since`): an arrival, a lost need, a release. Kept by the
    /// needed table and the arrivals; memory only (an open judges every held thing).
    judged: JMap<Tid, Since> = session,
    /// Things a minting of arrived while the node held none, by the pass place it arrived at
    /// (`Core::note_brought`), nothing of them forgotten since: a strong newly reaching one pulls
    /// nothing anew (`closure::refetch`). One goes once every pass in flight as it arrived
    /// ended (`retention::needed::Since`), or once content on it counts as never received
    /// (`Core::unreceived_on`). In memory only: an open starts it empty, so a strong then pulls
    /// anew.
    brought: JMap<Tid, u64> = session,
}
}

impl Waits {
    /// When `t` is judged, if it waits.
    pub(crate) fn since(&self, t: &Tid) -> Option<&Since> {
        self.judged.get(t)
    }
    /// Whether a minting of `t` arrived while none was held, nothing of it forgotten since.
    pub(crate) fn brought(&self, t: &Tid) -> bool {
        self.brought.contains_key(t)
    }
    /// `t` is judged in this transaction.
    pub(crate) fn released(&mut self, t: Tid) {
        self.judged.insert(t, Since::Now);
    }
}

impl Core {
    /// A minting of `t` arriving, not indexed yet: where the node holds none, nothing of `t` was
    /// forgotten (content on a thing counts as never received only while a minting of it is
    /// held, and forgetting keeps that commit known while a part of it may still bring the thing
    /// in), nor is before every pass in flight as it arrives ends (content waiting on it counts as
    /// never received once they end, spec/commits.md §4 Outside the node closure) unless it is forgotten
    /// sooner (a release, lost access), so `t` is `brought` until then (spec/sync-judgement.md §4
    /// Dropped bodies). Not judged on the arriving commit: a minting needs no authority, and any
    /// writer may mint a held thing again; one held already brings nothing.
    pub(crate) fn note_brought(&mut self, t: Tid) {
        if self.mintings(&t).next().is_none() {
            let p = self.place;
            self.ix.needed.brought.insert(t, p);
        }
    }

    /// Content on `t` counts as never received from now: `t` is brought no more (`brought`).
    /// Called by the steps content leaves by, never by a forgetting path itself, so no path can
    /// skip it: a held commit's parts forgotten as never received (`apply::unindex_unreceived`,
    /// `retention::forget`'s `unreceive`), a stored pending copy or its parts going unapplied
    /// (`apply::drop_pending`, `retention::take_parts`).
    pub(crate) fn unreceived_on(&mut self, t: &Tid) {
        self.ix.needed.brought.remove(t);
    }

    /// `t` arrived (its record learned or awaited, its minting held while content waits on it):
    /// judged once the pass that brought it ends (`retention::needed::Since`).
    pub(crate) fn note_arrived(&mut self, t: Tid) {
        let s = self.st.flights.since_arrival(self.place);
        self.ix.needed.judged.insert(t, s);
    }
}

/// The table's place in the fixed order (`memo::Verdicts`).
pub(crate) const STRATUM: u8 = 5;

/// The needed table (`Tables::needed`).
pub(crate) type Table = Verdicts<Tid, Fate>;

/// A new table, its subjects the things whose record or secrets are held and those waiting.
pub(crate) fn table(st: &State) -> Table {
    Verdicts::new("needed", STRATUM, st.ix.held.records_feed(), st.ix.held.records_removals()).also(st.ix.needed.judged.feed(), st.ix.needed.judged.removals())
}

/// Whether the table may give a key now (`Verdicts::may_be_due`).
pub(crate) fn may_be_due(core: &crate::engine::Core) -> bool {
    core.tables.needed.as_ref().is_some_and(|t| t.may_be_due())
}

/// `t`'s verdict (the module doc).
fn judge(j: &mut Judge<'_, '_>, t: &Tid) -> Fate {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("needed: things judged", 1);
    let st = j.st();
    if st.ix.closure.holds(t) {
        return Fate::Stays;
    }
    match excess(j, t) {
        Err(_) => Fate::Unjudged,
        Ok(false) => Fate::Stays,
        Ok(true) => match st.ix.needed.judged.get(t) {
            None => Fate::Unnoted,
            Some(s) if st.flights.over(s) => Fate::Goes,
            Some(_) => Fate::Waits,
        },
    }
}

/// Whether the held state agrees with verdict `v` of `t`: a wait noted exactly while it waits.
fn agrees(tx: &mut Tx<'_>, t: &Tid, v: &Fate) -> bool {
    let waits = tx.core.ix.needed.judged.contains_key(t);
    match v {
        Fate::Stays => !waits,
        Fate::Waits => waits,
        Fate::Unjudged => true,
        Fate::Unnoted | Fate::Goes => false,
    }
}

/// Acts on every key whose verdict the held state disagrees with: a wait dropped or noted, and
/// what goes, gone (`go`). The keys acted on, with their verdicts.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<Vec<(Tid, Fate)>> {
    let Some(mut t) = tx.core.tables.needed.take() else { return Ok(Vec::new()) };
    let keys = t.due(tx, |tx, k| holds_any(tx.core, k) || tx.core.ix.needed.judged.contains_key(k), |tx, k| judge(&mut Judge::of(tx), k), agrees);
    let out: Vec<(Tid, Fate)> = keys.into_iter().filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
    tx.core.tables.needed = Some(t);
    let mut goes = BTreeSet::new();
    for (k, v) in &out {
        match v {
            Fate::Stays => drop(tx.core.ix.needed.judged.remove(k)),
            Fate::Unnoted => {
                let p = tx.core.place;
                tx.core.ix.needed.judged.insert(*k, Since::At(p));
            }
            Fate::Goes => drop(goes.insert(*k)),
            Fate::Waits | Fate::Unjudged => {}
        }
    }
    if !goes.is_empty() {
        go(tx, goes)?;
    }
    Ok(out)
}

/// What the node holds of a thing (spec/history.md §12 What a held thing needs): the one rule
/// both a pass end and a release judge by (`settle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holding {
    /// All of it: in the node closure or leaving it and not released yet, or a retained copy.
    Whole,
    /// Its certificates alone (its record, role parts and secrets, `forget::content`
    /// not): a held thing needs it, or an own self-removal from it waits to be sealed.
    Certificates,
    /// Nothing: it goes whole, with `reached`, every thing needing it (`search`).
    Nothing,
}

/// What the node holds of `t` (`Holding`), by its state alone: never by what arrived when.
/// `reached` as `search` leaves it.
pub(crate) fn holding(j: &mut Judge<'_, '_>, t: &Tid, reached: &mut Reached) -> Result<Holding> {
    Ok(match search(j, t, reached)? {
        Some((x, Root::Held | Root::Copy)) if x == *t && whole(j.st(), t) => Holding::Whole,
        Some(_) => Holding::Certificates,
        None => Holding::Nothing,
    })
}

/// Whether the node holds a content part on `t` (`forget::content`): what a thing held as
/// certificates loses. O(the commits on `t`).
pub(crate) fn holds_content(core: &State, t: &Tid) -> bool {
    core.on_thing(t).any(|c| core.ix.commits.get(&c).is_some_and(|m| !m.view.kind.is_role() && m.view.aspects.iter().enumerate().any(|(ai, a)| a.tid == *t && super::forget::content(&a.ak) && m.holds(ai))))
}

/// Whether a held commit holds a part on `t` (read by thing, so a commit on another thing moves nothing).
fn held_part_on(core: &State, t: &Tid) -> bool {
    core.on_thing(t).any(|c| core.ix.commits.get(&c).is_some_and(|m| m.view.aspects.iter().enumerate().any(|(ai, a)| a.tid == *t && m.holds(ai))))
}

/// Whether a part on `(t, ak)` applies here (spec/commits.md §4 Outside the node closure): it is
/// no content (`forget::content`), or `t` is held whole (`whole`). Else it waits for `t` to enter
/// (`apply::Reason::Outside`).
pub(crate) fn applies_on(core: &State, t: &Tid, ak: &osis_base::Ak) -> bool {
    !super::forget::content(ak) || whole(core, t)
}

/// Whether the node holds `t` whole, so content on it applies (spec/commits.md §4 Outside the
/// node closure, spec/keys.md §12 Lost): the node closure reads it (`closure::reads`:
/// in the local part or a read sync unit, held or leaving), or it is a retained copy. Invariant:
/// content applies on a thing only where the node's roles read it now. Whatever blob carries a
/// part, under whichever unit, opened by whichever held secret, and whenever it arrives against
/// a loss, a thing kept in a blind store or outside the node closure takes none of its content.
pub(crate) fn whole(core: &crate::engine::State, t: &Tid) -> bool {
    crate::closure::reads(core, t) || super::forget::is_copy(core, t)
}

/// Whether the node holds a part on `(t, ak)` once it arrives: `t`'s record is held and the part
/// applies (`applies_on`). Such a part missing keeps its commit's header (spec/history.md §12 A
/// released thing).
pub(crate) fn takes_part(core: &State, t: &Tid, ak: &osis_base::Ak) -> bool {
    core.created(t).is_some() && applies_on(core, t, ak)
}

/// Whether the node holds the commit minting `t` (a held `created.0` part on it): then it judges
/// which sync units hold `t` by its own view (spec/commits.md §4 Pending storage, Outside the
/// node closure). Until then a strong bringing `t` in may come with its record in one transaction
/// (the commit minting it), which pulls nothing anew (spec/sync-judgement.md §4 Dropped bodies),
/// so what waits on `t` is kept while its commit is carried (`apply::carriers`). O(the commits on
/// `t`'s `created.0`).
pub(crate) fn minted_here(core: &State, t: &Tid) -> bool {
    let Ok(ak) = osis_base::Ak::new("created.0") else { return false };
    core.ix.by_aspect.get(&(*t, ak.clone())).is_some_and(|cs| cs.iter().any(|(_, c)| core.ix.commits.get(c).is_some_and(|m| m.aspect(t, &ak).is_some_and(|ai| m.holds(ai)))))
}

/// Whether the node holds more of `t` than `holding` allows.
fn excess(j: &mut Judge<'_, '_>, t: &Tid) -> Result<bool> {
    let st = j.st();
    if !holds_any(st, t) {
        return Ok(false);
    }
    Ok(match holding(j, t, &mut Reached::new())? {
        Holding::Whole => false,
        Holding::Certificates => holds_content(st, t),
        Holding::Nothing => true,
    })
}

/// Why a thing is kept for itself (the module doc, `rooted`).
#[derive(Clone, Debug)]
pub(crate) enum Root {
    /// In the node closure, or leaving it and not released yet.
    Held,
    /// A retained copy (`keys::lost`, `forget::is_copy`).
    Copy,
    /// An own self-removal from it waits to be sealed under its units.
    SelfRemoval(osis_base::CommitId),
    /// A link or locator being redeemed names it (spec/sync-set.md §4): what a delivery brings toward
    /// reaching it stays for the next.
    Redeemed,
    /// What waits under Pending storage awaits its record or its entry into the node closure
    /// (`apply::awaited`): nothing on it applies before its record, nor content before it
    /// enters, so what came for it pends, kept while carried. An entry is awaited only until the
    /// node holds the commit minting it: then nothing carries what waits on it
    /// (`apply::carriers`).
    Awaited,
}

/// Why `x` needs `t` held (the module doc, `needs`).
#[derive(Clone, Debug)]
pub(crate) enum Need {
    /// `x`'s record names `t` mint admin, or a held grant write on it that could have applied names it as actor.
    Named,
    /// A pending commit `t` signed, or one awaiting `t`'s record first, writes on `x`.
    Pending(osis_base::CommitId),
    /// A held commit acting as `t` writes on `x`: `t`'s record judges it.
    Acting(osis_base::CommitId),
    /// `x` is in the node closure and a held commit on `t` has a part missing on it.
    Missing(osis_base::CommitId),
    /// `x` is in the node closure and its aspect holds a strong to `t`.
    Strong(osis_base::Ak),
}

/// Why `t` is kept for itself (the module doc), if it is.
pub(crate) fn rooted(core: &State, t: &Tid) -> Option<Root> {
    let cl = &core.ix.closure;
    if cl.holds(t) || cl.left().contains_key(t) {
        return Some(Root::Held);
    }
    if super::forget::is_copy(core, t) {
        return Some(Root::Copy);
    }
    if core.followed.contains(t) {
        return Some(Root::Redeemed);
    }
    if core.ix.awaits.contains_key(&crate::apply::Await::Record(*t)) || (core.ix.awaits.contains_key(&crate::apply::Await::Enters(*t)) && !minted_here(core, t)) {
        return Some(Root::Awaited);
    }
    // an own self-removal from it waits to be sealed under its units (`waits::held::wait_if_own`)
    core.ix.held_wait.iter().find(|c| core.ix.commits.get(c).is_some_and(|m| m.view.aspect(t, "roles.0").is_some())).map(|c| Root::SelfRemoval(*c))
}

/// The things that need `t` held (the module doc), but `t`, each with why (one thing may come
/// more than once): those whose record names it, or a grant write on them that could have applied, those in the node closure whose state holds a strong to it
/// (`refs::to`), those a
/// pending commit it signed or whose first awaited record it is (`Indexes::pend_by`) writes on
/// (a record only another part awaits is due once the commit pends on it), and, in the node
/// closure, those a held commit on it has a part missing on and those a grant write on it names
/// holder. The rule (`holding`) and the explainer (`Engine::why_kept`)
/// both read it.
pub(crate) fn needs(j: &mut Judge<'_, '_>, t: &Tid) -> Result<Vec<(Tid, Need)>> {
    let core = j.st();
    // a pending commit it signed or whose record it awaits first (`pend_by`), on the things it
    // writes on (`pend::Found::on`), as if held
    let pending = core.ix.pend_by.get(t).into_iter().flatten().flat_map(|c| core.ix.pend_found.get(c).into_iter().flat_map(|f| f.on.iter()).map(move |x| (*x, Need::Pending(*c))));
    // a held commit on it still waiting for a part (counted missing), by the things the node
    // closure holds those parts are on (spec/history.md §12: one the node fetches again): what
    // arrives there may reference it, and the commit stays whole for it
    let waiting = core.on_thing(t).flat_map(|c| core.ix.commits.get(&c).into_iter().flat_map(move |m| m.missing_parts().filter_map(move |ai| m.view.aspects.get(ai).map(|a| (a.tid, Need::Missing(c)))))).filter(|(x, _)| core.ix.closure.holds(x));
    // a held commit naming it as purge author (a member of its path, `apply::header_wait`), on the
    // things it writes on: its path lists it, so its record judges the commit (spec/commits.md §4
    // Unjudgeable)
    let acting = core.acting_for(t).flat_map(|c| core.ix.commits.get(&c).into_iter().flat_map(move |m| m.view.aspects.iter().map(move |a| (a.tid, Need::Acting(c)))));
    let names = |x: &&Tid| core.mint_admin(x) == Some(*t) || core.timelines().on(x).is_some_and(|on| on.once_named(&osis_base::Actor::Thing(*t)));
    let named = core.ix.held.named_on(t).filter(names).map(|x| (*x, Need::Named));
    let mut out: Vec<(Tid, Need)> = named.chain(pending).chain(acting).chain(waiting).collect();
    // a strong from a thing the node closure holds (a weak only points; one kept only
    // as a certificate needs nothing by what its state names)
    let refs = crate::engine::refs::to(j.rows(), t)?;
    // a strong in a held body of a thing whose history holds its targets (`refs::kept`)
    let kept = crate::engine::refs::kept::to(j.rows(), t)?;
    out.extend(kept.into_iter().filter(|(s, _)| core.ix.closure.holds(s)).map(|(s, ak)| (s, Need::Strong(ak))));
    for r in refs {
        if crate::engine::refs::holds_target(r.kind, &r.ak) && core.ix.closure.holds(&r.source) {
            out.push((r.source, Need::Strong(r.ak)));
        }
    }
    out.retain(|(x, _)| x != t);
    Ok(out)
}

/// What `search` reached: each thing with the thing it needs and why (`None` for the start).
pub(crate) type Reached = BTreeMap<Tid, Option<(Tid, Need)>>;

/// Walks the needs up from `t` (`needs`), breadth first, to the first rooted thing: that thing
/// and why it is rooted, its chain to `t` in `reached`. `None` when nothing rooted needs `t`,
/// through any chain of needs: `reached` then holds `t` and every thing needing it, none rooted.
pub(crate) fn search(j: &mut Judge<'_, '_>, t: &Tid, reached: &mut Reached) -> Result<Option<(Tid, Root)>> {
    reached.insert(*t, None);
    let mut todo = std::collections::VecDeque::from([*t]);
    while let Some(x) = todo.pop_front() {
        if let Some(r) = rooted(j.st(), &x) {
            return Ok(Some((x, r)));
        }
        for (y, why) in needs(j, &x)? {
            if let std::collections::btree_map::Entry::Vacant(e) = reached.entry(y) {
                e.insert(Some((x, why)));
                todo.push_back(y);
            }
        }
    }
    Ok(None)
}

/// Whether anything of `t` is held: its record, its secrets, a pending part awaiting its record
/// or its entry, or a part on it of a held commit (not one counting as never received: the
/// header a commit with parts elsewhere keeps when `t` goes).
pub(crate) fn holds_any(core: &State, t: &Tid) -> bool {
    core.created(t).is_some() || crate::apply::awaited(core, t) || held_part_on(core, t)
}

/// Judges the things whose wait is over (`settle`) by what the node holds of each (`holding`):
/// one held as certificates loses its content as never received (`forget::Scope::Local`), and
/// every one nothing rooted needs goes, with what only it kept, whole, as never received
/// (`forget::Scope::Whole`), its secrets, record, role arrival and wait with it.
fn go(tx: &mut Tx<'_>, due: BTreeSet<Tid>) -> Result<()> {
    let mut gone: BTreeSet<Tid> = BTreeSet::new();
    let mut content: BTreeSet<Tid> = BTreeSet::new();
    for t in due {
        if gone.contains(&t) || !holds_any(tx.core, &t) {
            continue;
        }
        let mut reached = Reached::new();
        let h = holding(&mut Judge::of(tx), &t, &mut reached)?;
        // scale checks: a pass end judges the things due, each searching what needs it
        osis_base::costs::count("needed: things judged", 1);
        osis_base::costs::count("needed: things searched", reached.len() as u64);
        match h {
            Holding::Whole => {}
            Holding::Certificates => {
                if holds_content(tx.core, &t) {
                    content.insert(t);
                }
            }
            Holding::Nothing => gone.extend(reached.into_keys()),
        }
    }
    content.retain(|t| !gone.contains(t));
    osis_base::costs::count("needed: things stripped", content.len() as u64);
    super::forget::forget(tx, super::forget::Scope::Local(&content))?;
    gone.retain(|t| holds_any(tx.core, t));
    if gone.is_empty() {
        return Ok(());
    }
    osis_base::costs::count("needed: things dropped", gone.len() as u64);
    // what waits on a thing going whole goes with it, as never received
    for t in &gone {
        crate::apply::unreceive_outside(tx, t)?;
    }
    // the role commits with a part on them
    let core = &*tx.core;
    let roles: BTreeSet<osis_base::CommitId> = gone.iter().flat_map(|t| core.ix.held.commits_on(t).map(|c| c.id).chain(core.on_thing(t).filter(|c| core.ix.commits.get(c).is_some_and(|m| m.view.kind.is_role())))).collect();
    // what their `roles.0` entries keyed goes with the parts (as a destruction's, `destroy::destroy_thing`)
    for id in &roles {
        crate::apply::validity::unkey_holders(tx, id, &|t| gone.contains(t))?;
    }
    super::forget::forget(tx, super::forget::Scope::Whole(&gone))?;
    // perm's held set reads each such commit left without its parts on them (one gone whole
    // left it with its record, `apply::unindex`)
    for id in roles {
        let Some((view, path)) = tx.core.ix.commits.get(&id).map(|m| (m.view.clone(), m.header.path.clone())) else { continue };
        let parts = crate::apply::perm_parts(tx, &id)?;
        crate::apply::validity::hold_role_commit(tx.core, &view, &path, &id, &parts);
        crate::engine::index::put_perm(tx, &id, &parts, Shred::Yes)?;
    }
    for t in &gone {
        super::destroy::note(tx, t, false);
        crate::per_unit::opened::forget_thing(tx, t);
        crate::keys::lost::drop_secrets(tx, t);
        tx.core.ix.needed.judged.remove(t);
        crate::waits::held::forget_thing(tx, t);
        if tx.core.created(t).is_some() {
            tx.txn.remove_local(&[crate::engine::records::CREATED, t.as_bytes()].concat(), Shred::Yes)?;
            tx.core.ix.held.forget_record(t);
            tx.core.reach.forget(t);
        }
    }
    tx.core.update_timelines();
    crate::apply::rejudged(tx, true)?;
    Ok(())
}
