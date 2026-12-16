//! Addenda (spec/validity.md §2.3 Addenda, Writing): a witness's writes to a removal for the
//! content of a lowered node it received and the remover had not, written unasked by one state
//! rule. For each explicit lowering R makes below write (below admin, for admin-only content) in
//! this node's view (R's own node included), the content commits of the lowered node in R's
//! window (`window`: received by R's `ts` and before R), not listed by its frontier, on each thing
//! N it is lowered on, are its candidates (`gather`); while one of them is one an
//! addendum this node wrote now would vouch for and no counting addendum of its own vouches for
//! it, it owes one addendum on N keyed by R listing every candidate (`unvouched`, `may_vouch`), written once
//! N is in its node closure and this node may write there (`decide`).
//!
//! Invariant: what is owed is a function of the held set, the receipts and the trust set (the
//! walk, the counting addenda, the clock), never of what this node wrote before, so an open
//! re-derives it and nothing about it is durable. A judgement gathers (`gather`: whether R
//! applies, its candidates) and then decides (`decide`: this node's roles, its own counting
//! addenda, the node closure, whether it may write there). The gathering is a verdict table
//! (`Table`, notes/engine-verdicts.md): judged again exactly where what it read moved, each read
//! at the grain of the answer (`gather`), so a write on a grant after R, a delta received after
//! R, another grant's change or a removed party's commits on grants R does not write gather
//! nothing. The window closes at R's own arrival, so its candidates' receipts are final once R
//! is held. The decide is followed (`Core::addenda_owed`, `memo::Effects` per removal): settled
//! again exactly where something it read moved. It reads this node's role on each thing with an
//! unvouched candidate as a row (`flows::Kept::own_roles`), so a role change there that leaves this
//! node's role as it was decides nothing. So a removal owing nothing costs nothing per step, and
//! a node ingesting a history it received after it (a joiner) judges each removal once.
//!
//! Who writes each input: R, the candidates and every addendum are their authors' word (a
//! removed party may sign any number, at any key and `ts`; any writer writes `addenda.0`); the
//! walk and layer 2 judge them all. An addendum is content: it moves no component, so a flood of
//! them gathers nothing; one keyed by R decides R again, once per addendum. This node writes only
//! what it received and could vouch for itself, so a forged addendum or a flood of a removed
//! party's commits makes it write nothing it would not write from the honest ones: a removed
//! party's commits after R are not candidates (ordered after R, or received after its `ts` or
//! after R: a remover's clock running ahead lengthens nothing).

use crate::engine::write::{MayWrite, may_write_on};
use crate::engine::{Core, Engine, State, Step, Tx};
use crate::error::Result;
use osis_base::{CommitId, Role, Tid, Ts, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_schema::Codec;
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Asked for by every change of `Indexes::addenda_gathered` (`maps::Sole`).
pub struct Gathering(());

/// What a removal owes at this node and may write now, per thing: the commits its addendum
/// there lists (`decide`).
pub(crate) type Owes = Arc<BTreeMap<Tid, BTreeSet<CommitId>>>;

/// The gather table's place in the fixed order (`memo::Verdicts`): with the flows.
pub(crate) const STRATUM: u8 = 6;

/// The gather table (`Tables::addenda`): each held removal's gathering (`gather`), `None` for a
/// held commit that is no removal.
pub(crate) type Table = osis_base::memo::Verdicts<CommitId, Option<Arc<Gathered>>>;

/// A new table, its subjects the held commits that are removals (`is_removal`).
pub(crate) fn table(commits: &crate::engine::Commits) -> Table {
    osis_base::memo::Verdicts::new("addenda: gathered", STRATUM, commits.feed(), commits.removals())
}

/// Whether held commit `r` is an explicit lowering this node judges addenda for: a role commit
/// with a frontier (a fact of its header).
fn is_removal(st: &State, r: &CommitId) -> bool {
    st.ix.commits.get(r).is_some_and(|m| m.view.kind.is_role() && m.view.frontier.is_some())
}

/// Whether a commit received at `got` is in removal R's window at this node (spec/validity.md
/// §2.3 Addenda, Writing): received by R's `ts` and before R itself (R's first arrival `r_got`,
/// both by the wall clock; the same millisecond is not before). The second bound keeps a
/// remover's fast clock from lengthening the window past R's arrival: what arrives after a
/// witness holds R is never vouched for, however far R's `ts` is ahead.
pub(crate) fn window(got: osis_base::Time, r_ts: Ts, r_got: osis_base::Time) -> bool {
    got.0 <= r_ts.wall_ms().0 && got.0 < r_got.0
}

/// What a judgement of removal R gathers (`gather`): whether it applies, and its candidates, read
/// off R's standing in the walk (applied, the cuts it makes) and the commits held before it with
/// their receipts: the gather table's verdict (`Table`), kept per removal
/// (`Indexes::addenda_gathered`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gathered {
    /// R applies in this node's walk.
    applies: bool,
    /// Candidates per thing: each commit with the roles its listed parts need.
    addenda: BTreeMap<Tid, BTreeMap<CommitId, BTreeSet<Role>>>,
}


/// The decides followed (`Core::addenda_owed`) and the own-role rows each last read
/// (`flows::Kept::own_roles`): a row is held while a followed decide's last settle read it, and goes
/// with the last such reader (one settled to read it no more, or no longer followed), so the
/// rows follow the removals that still need a role read, never every thing once read.
#[derive(Clone)]
pub(crate) struct Decides {
    fx: osis_base::memo::Effects<CommitId, Owes>,
    /// The things each followed removal's last settle read its role on.
    read: BTreeMap<CommitId, BTreeSet<Tid>>,
    /// The removals whose last settle read the role on each thing.
    readers: BTreeMap<Tid, BTreeSet<CommitId>>,
}

impl Default for Decides {
    fn default() -> Self {
        Decides { fx: osis_base::memo::Effects::new("addenda: owed"), read: BTreeMap::new(), readers: BTreeMap::new() }
    }
}

impl Decides {
    /// Whether a decide waits to run: its reads moved since it last ran (`write_owed`).
    pub(crate) fn may_be_due(&self) -> bool {
        self.fx.may_be_due()
    }

    /// `r` read the roles on `things` at its last settle: the rows read by it alone before and
    /// not now go.
    fn note_read(&mut self, core: &Core, r: &CommitId, things: BTreeSet<Tid>) {
        let was = if things.is_empty() { self.read.remove(r) } else { self.read.insert(*r, things.clone()) };
        for t in was.iter().flatten().filter(|t| !things.contains(t)) {
            self.unread(core, r, t);
        }
        for t in things {
            self.readers.entry(t).or_default().insert(*r);
        }
    }

    fn unread(&mut self, core: &Core, r: &CommitId, t: &Tid) {
        let Some(rs) = self.readers.get_mut(t) else { return };
        rs.remove(r);
        if rs.is_empty() {
            self.readers.remove(t);
            core.flows.own_roles.unfollow(t);
        }
    }

    /// Follows `r`'s decide no more: the rows it alone read go.
    fn unwant(&mut self, core: &Core, r: &CommitId) {
        self.fx.unwant(r);
        self.note_read(core, r, BTreeSet::new());
    }
}

/// Writes every addendum owed: gathers the removals due (`Table`), then, while this node writes
/// addenda (`Engine::write_addenda`), decides
/// every followed removal whose reads moved (`Core::addenda_owed`) and writes what one owes, each
/// removal's addenda in a step of its own (`Tx::step`): one that fails leaves nothing, is
/// reported (an `uncommitted` notification) and is decided again at the next call. An addendum
/// owed on a thing outside the node closure, or one this node may write on only once its minting
/// or keys arrive, is decided again when that moves, as any other read of the decide.
pub(crate) fn write_owed(tx: &mut Tx<'_>) -> Result<()> {
    let mut ds = std::mem::take(&mut tx.core.addenda_owed);
    let mut out = Ok(());
    // to a fixpoint: a write moves what the table follows (an undone failed one too), seldom a
    // gathering, so the table is drained before the transaction's end asks what moved. It ends:
    // a gathering moves only with a grant's history up to its removal's `ts` or the held deltas
    // in its window; an own addendum is content received now, past every held removal's window,
    // so a round past the first follows an undone write (gathered as before) or a commit the
    // write brought in, once each (notes/engine.md, The transaction's end)
    let mut first = true;
    while gather_due(tx, &mut ds) || first {
        first = false;
        if tx.core.faults.no_addenda || out.is_err() {
            break;
        }
        // partway through an input the decides wait for its end (`engine::own`)
        if !tx.core.writes_own(ds.fx.may_be_due()) {
            break;
        }
        // a decide reads its roles as rows: brought up to date before asking what moved
        refresh_roles(tx.core);
        out = decide_due(tx, &mut ds);
    }
    tx.core.addenda_owed = ds;
    out
}

/// Keeps each removal's gathering as the gather table judges it (`Indexes::addenda_gathered`),
/// following its decide while it has one. Whether a gathering changed.
fn gather_due(tx: &mut Tx<'_>, ds: &mut Decides) -> bool {
    let Some(mut t) = tx.core.tables.addenda.take() else { return false };
    let me = tx.core.tid();
    let due = t.due(tx, |tx, r| is_removal(&tx.core.st, r), |tx, r| gather(crate::engine::judge::Judge::of(tx).st(), r, me).map(Arc::new), |tx, r, v| tx.core.ix.addenda_gathered.get(r) == v.as_ref());
    for r in due.iter().copied() {
        let g = t.verdict(&r).flatten();
        match &g {
            Some(_) => ds.fx.want(r),
            None => ds.unwant(tx.core, &r),
        }
        match g {
            Some(g) => tx.core.ix.addenda_gathered.own(Gathering(())).insert(r, g),
            None => tx.core.ix.addenda_gathered.own(Gathering(())).remove(&r),
        };
    }
    tx.core.tables.addenda = Some(t);
    !due.is_empty()
}

/// Decides every followed removal whose reads moved and writes what it owes, until none moved
/// but those that failed: an addendum written moves its removal's decide (its own counting
/// addendum), which then owes nothing there.
fn decide_due(tx: &mut Tx<'_>, ds: &mut Decides) -> Result<()> {
    let (mut wrote, mut failed) = (BTreeSet::new(), BTreeSet::new());
    loop {
        let due: Vec<CommitId> = ds.fx.due().into_iter().filter(|r| !failed.contains(r)).collect();
        if due.is_empty() {
            break;
        }
        for r in due {
            osis_base::costs::count("addenda: removals judged", 1);
            let mut owes = None;
            let settled = ds.fx.try_settle(&r, || {
                let (v, read) = decide(tx, &r)?;
                owes = Some((v.clone(), read));
                Ok::<_, crate::Error>(v)
            });
            if let Err(e) = settled {
                report(tx, r, &e);
                failed.insert(r);
                continue;
            }
            let Some((owes, read)) = owes else { continue };
            ds.note_read(tx.core, &r, read);
            if owes.is_empty() {
                continue;
            }
            debug_assert!(!wrote.contains(&r), "an addendum written here does not count here: {r:?} on {:?}", owes.keys().collect::<Vec<_>>());
            if !wrote.insert(r) {
                failed.insert(r);
                continue;
            }
            let written = tx.step(Step::Addenda, |tx| {
                for (n, lists) in owes.iter() {
                    write_entry(tx, *n, &r, lists.clone())?;
                }
                Ok(())
            });
            if let Err(e) = written {
                report(tx, r, &e);
                failed.insert(r);
            }
        }
    }
    // decided again at the next call
    for r in failed {
        ds.fx.unwant(&r);
        ds.fx.want(r);
    }
    Ok(())
}

/// Reports a judgement or write of removal `r`'s addenda failing.
fn report(tx: &mut Tx<'_>, r: CommitId, e: &crate::Error) {
    tx.core.events.notify(crate::Note::uncommitted(Vec::new(), format!("addenda answering removal {}: {e}", osis_base::hex::encode(&r.0))), tx.core.mono);
}

/// What removal `r` owes at this node and may write now (`Owes`; `Core::addenda_owed` follows
/// it), with the things whose role row it read: what its kept gathering leaves unvouched (`unvouched`), on the things in
/// the node closure this node may write `addenda.0` on now (`may_write_on`, the role read
/// as a row only where a candidate is unvouched). Every read is stamped, so it is decided again
/// exactly where one moves: this node's role on a thing with an unvouched candidate, its own
/// counting addenda (`Indexes::addenda_keyed` by R, their validity), the candidates still held,
/// a thing entering the node closure, its minting or keys arriving.
fn decide(tx: &mut Tx<'_>, r: &CommitId) -> Result<(Owes, BTreeSet<Tid>)> {
    let (mut out, mut read) = (BTreeMap::new(), BTreeSet::new());
    let me = tx.core.tid();
    if !tx.core.ix.commits.contains_key(r) {
        return Ok((Arc::new(out), read));
    }
    let Some(g) = tx.core.ix.addenda_gathered.get(r).cloned() else { return Ok((Arc::new(out), read)) };
    for (n, (lists, needs)) in unvouched(tx.core, r, &g, me) {
        read.insert(n);
        if !may_vouch(own_role(tx.core, n), &needs) {
            continue;
        }
        if tx.core.ix.closure.holds(&n) && may_write_on(tx, &n)? == MayWrite::Yes {
            out.insert(n, lists);
        }
    }
    Ok((Arc::new(out), read))
}

/// This node's role on `n` now, as its row (`flows::Kept::own_roles`).
fn own_role(core: &mut Core, n: Tid) -> Option<Role> {
    match osis_base::memo::Cutoff::get_in(core, |c| &c.flows.own_roles, &n, own_role_now) {
        Ok(r) => r,
        Err(e) => match e {},
    }
}

/// `flows::Kept::own_roles`' derivation.
fn own_role_now(core: &mut Core, n: &Tid) -> std::result::Result<Option<Role>, std::convert::Infallible> {
    Ok(core.role_now(&core.tid(), n))
}

/// Brings `flows::Kept::own_roles` up to date.
fn refresh_roles(core: &mut Core) {
    let Ok(_) = osis_base::memo::Cutoff::refresh_in(core, |c| &c.flows.own_roles, own_role_now);
}

/// Tests: whether removal `r`'s addenda are still to judge (its gathering kept differs from
/// its verdict, or its decide unsettled).
#[cfg(test)]
pub(crate) fn owing(core: &Core, r: &CommitId) -> bool {
    let gathered = core.tables.addenda.as_ref().and_then(|t| t.verdict(r));
    gathered.is_none_or(|g| core.ix.addenda_gathered.get(r) != g.as_ref()) || core.addenda_owed.fx.wants(r) && core.addenda_owed.fx.current(r).is_none()
}

impl Gathered {
    /// Tests: whether it lists candidate `c` on some thing.
    #[cfg(test)]
    pub(crate) fn lists(&self, c: &CommitId) -> bool {
        self.addenda.values().any(|cs| cs.contains_key(c))
    }
}

/// Tests: the own-role rows held (`flows::Kept::own_roles`).
#[cfg(test)]
pub(crate) fn rows_held(core: &Core) -> usize {
    core.flows.own_roles.rows_held()
}

/// Writes one `addenda.0` entry on `n` keyed by removal `r` listing `lists`: a new entry of this
/// delta's own (`put_new`, spec/data-model.md §9), whatever this node holds at the key (another's
/// addendum to `r`).
fn write_entry(tx: &mut Tx<'_>, n: Tid, r: &CommitId, lists: BTreeSet<CommitId>) -> Result<()> {
    let mut mu = crate::Mutation::new();
    mu.op(n, &ct::ADDENDA, PathOp { path: vec![PathSeg::Key(Value::bytes(&r.0))], op: Op::Put(ct::Frontier { commits: lists }.to_value()) })?;
    Engine::commit_tx(tx, mu)?;
    Ok(())
}

/// What a judgement of removal `r` at this node (account `me`) gathers (`Gathered`); `None`: it
/// never owes (not held, not a role commit with a frontier).
/// The candidates (spec/validity.md §2.3 Addenda, Writing): for each explicit lowering R makes
/// in this node's view of a node X other than this one below write on a thing N, X's plain
/// content commits on N or acting for N (no role-class or admin-only part), and for each below
/// admin, X's commits with admin-only content on N that is not role-class, ordered before R,
/// received in R's window and not listed by its frontier, no snapshot or purge request, each with
/// the role it needs.
///
/// Its reads, each stamped at the grain the answer has: R's header and grant writes; per grant R
/// writes, its history up to R's `ts` (whether R applies there, whether each write cuts:
/// `Timelines::history_to`), so a write on the grant after R moves nothing; per hop R cuts, the
/// deltas stated through it received in R's window (`Timelines::stated_to`), so a delta received
/// after R moves nothing; and each candidate's presence. What it reads of every other delta
/// through the hop (header, receipt, stated path) is that commit's own and never changes while
/// held, so it is read unrecorded: whether it is a candidate turns only with its coming or going.
/// So a grant cut and given again k times gathers each removal once per change of its own window,
/// never once per later write through the grant.
fn gather(st: &State, r: &CommitId, me: Tid) -> Option<Gathered> {
    use osis_base::memo::unrecorded;
    osis_base::costs::count("addenda: gathered", 1);
    let mut out = Gathered::default();
    let m = st.ix.commits.get(r)?;
    let frontier = m.view.frontier.clone()?;
    let rc = st.ix.held.grant_commit(r)?;
    let tls = st.timelines();
    let applied = |k: u32, op: &osis_perm::GrantOp| tls.history_to(&(op.holder, op.target), m.view.ts).applied(&osis_perm::WriteId(*r, k));
    // R not applying (dropped, or its author's authority in fork) owes nothing; it may come
    // to apply, and then its grant's history moves at its key
    out.applies = (0u32..).zip(&rc.ops).any(|(k, op)| applied(k, op).is_some());
    if !out.applies {
        return Some(out);
    }
    // R's window by receipt (`window`): none where it closes before it opens
    let Some(upto) = m.received.0.checked_sub(1).map(|x| x.min(m.view.ts.wall_ms().0)) else { return Some(out) };
    // each cut R makes (spec/validity.md §2.4 Writing): an applied write taking its hop
    // below write, or below admin
    for (k, op) in (0u32..).zip(&rc.ops) {
        let Some(a) = applied(k, op) else { continue };
        // below write it cuts plain content, below admin admin-only content (a removal both)
        let cuts: Vec<Role> = [Role::Write, Role::Admin].into_iter().filter(|r| a.cuts(*r)).collect();
        if cuts.is_empty() {
            continue;
        }
        let hop = (op.holder, op.target);
        // the content commits with a delta stated along a path with that hop
        for c in tls.stated_to(&hop, upto) {
            osis_base::costs::count("addenda: commits scanned", 1);
            let found = unrecorded(|| {
                let cm = st.ix.commits.get(&c)?;
                let v = &cm.view;
                // not made by itself; ordered before R (at its `ts` or earlier, spec/validity.md §2.1 Position); what
                // the frontier lists needs no addendum
                if v.author == me || v.purges || v.kind != osis_commit::Kind::Content || frontier.covers(&c) || v.ts > m.view.ts || !window(cm.received, m.view.ts, m.received) {
                    return Some(Vec::new());
                }
                let paths = (**tls).paths();
                Some((0u32..).zip(&v.aspects).filter_map(|(ai, x)| {
                    let below = if plain_ak(&x.ak) {
                        Role::Write
                    } else if admin_listable_ak(&x.ak) {
                        Role::Admin
                    } else {
                        return None;
                    };
                    (cuts.contains(&below) && paths.rests(&osis_perm::WriteId(c, ai)).is_some_and(|(hops, _)| hops.contains(&hop))).then_some((x.tid, below))
                }).collect::<Vec<_>>())
            });
            // a delta not held as a commit here, or a candidate: its presence is read
            if found.as_ref().is_none_or(|f| !f.is_empty()) && !st.ix.commits.contains_key(&c) {
                continue;
            }
            for (n, below) in found.into_iter().flatten() {
                out.addenda.entry(n).or_default().entry(c).or_default().insert(below);
            }
        }
    }
    Some(out)
}

/// What removal `r`, gathered as `g`, may owe at this node (account `me`), per thing: where one
/// of its candidates still held is one no counting addendum of this node's vouches for, every
/// candidate still held (the addendum's list) and the roles those unvouched need. It is owed
/// where this node holds one of those roles now (`may_vouch`: an addendum written now vouches as
/// a holder of the role a part needs). Reads, beside `g`, its own addenda keyed by R and their
/// validity (the epoch rule's counting among it) and the commits still held.
///
/// Who writes each input: R and the candidates are their authors' word, judged by the walk and
/// layer 2; every addendum on N (any writer's, a removed party's forged ones included) is judged
/// by the walk, and only this node's own valid ones stop it owing.
fn unvouched(core: &Core, r: &CommitId, g: &Gathered, me: Tid) -> BTreeMap<Tid, (BTreeSet<CommitId>, BTreeSet<Role>)> {
    let mut out = BTreeMap::new();
    if !g.applies {
        return out;
    }
    // an addendum is positioned after R: applying R moved the HLC to its `ts` (`Hlc::observe`),
    // so every `ts` this node stamps from then on is past it
    debug_assert!(core.ix.commits.get(r).is_none_or(|m| core.hlc.last() >= m.view.ts), "the HLC is at or past an applied removal's ts");
    for (n, cs) in &g.addenda {
        let held: Vec<(&CommitId, &BTreeSet<Role>)> = cs.iter().filter(|(c, _)| core.ix.commits.contains_key(c)).collect();
        // a valid addendum of this node's on N against R listing the commit, read by R
        // (`Indexes::addenda_keyed`), so another removal's addenda move nothing here
        let mine_on_n: Vec<CommitId> = core.ix.addenda_keyed.get(r).into_iter().flatten().filter(|(t, ac)| t == n && core.ix.commits.get(ac).is_some_and(|am| am.view.author == me && am.view.aspect(n, ct::ADDENDA_AK).is_some_and(|ai| am.valid_at(ai)))).map(|(_, ac)| *ac).collect();
        let vouched = |c: &CommitId| mine_on_n.iter().any(|ac| core.ix.addenda.get(&(*n, *ac)).is_some_and(|x| x.entries.iter().any(|(removal, list)| removal == r && list.contains(c))));
        let needs: BTreeSet<Role> = held.iter().filter(|(c, _)| !vouched(c)).flat_map(|(_, qs)| qs.iter().copied()).collect();
        if !needs.is_empty() {
            out.insert(*n, (held.into_iter().map(|(c, _)| *c).collect(), needs));
        }
    }
    out
}

/// Whether an addendum by a holder of `mine` vouches for a candidate needing one of `needs`
/// (`unvouched`): it holds write, and one of them.
fn may_vouch(mine: Option<Role>, needs: &BTreeSet<Role>) -> bool {
    mine >= Some(Role::Write) && needs.iter().any(|q| mine >= Some(*q))
}

/// Whether a part on admin-only `ak` is content an addendum by a witness holding admin may list
/// (spec/validity.md §2.3, Addenda: admin-only content that is not role-class).
pub(crate) fn admin_listable_ak(ak: &osis_base::Ak) -> bool {
    let s = ak.as_str();
    ak.admin_only() && !ct::is_role_class(s) && s != "created.0"
}

/// Whether a part on `ak` is plain content an addendum may list (spec/validity.md §2.3,
/// Addenda): no role-class or admin-only aspect, no creation record, no addendum.
pub(crate) fn plain_ak(ak: &osis_base::Ak) -> bool {
    let s = ak.as_str();
    !ct::is_role_class(s) && !ak.admin_only() && s != "created.0" && !ct::is_addenda(s)
}
