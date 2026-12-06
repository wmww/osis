//! Stated paths, accounts as ordinary things (notes/write-path.md §1-§3,
//! spec/permissions.md §1, §5, §8): an oracle of those notes,
//! greenfield, sharing nothing with `joint` (whose authority is a maximum over every path).
//! Findings: notes/reference-models.md (roles-model paths). README.md, Paths: what is assumed where the notes are
//! open, sizes, how to run.
//!
//! The rule under test.
//! - **Things and grants.** Signers and independent things share one namespace; a grant is
//!   (holder, target) with a role and an optional `until`; record grants stand at the start.
//!   Dependent things are not modelled (a descent of one step is the direct grant).
//! - **Commits.** One signer, a `ts`, the thing written (`on`) and a stated path [A1..Ak]: the
//!   commit uses the grants joining [signer, A1, .., Ak, on] and no other. Kinds: content, an
//!   grant write (setting a holder's grant on `on`; a lowering carries a frontier, a leaf of commit
//!   IDs per thing), an addendum (plain content naming a removal and commits it vouches for). A commit of several grant writes
//!   on one target (`World::commit`) is one part per write, consecutive in key order, the part on
//!   a grant of its own stated path last.
//! - **Grants in time.** A grant gives its role at `ts` while its `until` is later; a write
//!   giving no role at its own `ts` (none, or an `until` passed) is a removal. A write giving admin
//!   with a later `until` on a standing admin grant (an **end**) is a grant (`Rules::until`; as a
//!   lowering it fails a required gate either way).
//! - **Hops.** Consecutive members of [signer, A1..Ak, end] are joined by descent (the record
//!   grants down the mint chain) where the first is a mint ancestor of the second and the path does
//!   not mark the pair direct (`World::push_marked`), else by their direct grant. The end is the thing written, except for a grant write whose path ends at the
//!   holder of the grant it sets: a **self-removal**, needing admin on the holder (a signer
//!   leaving by itself states no hop).
//! - **Walk** (§5.1 along one path). Grant writes in key order
//!   (`ts`, signer, ID), skipping the drop set D. One applies iff every grant of its path gives
//!   admin at its `ts`; a self-removal only lowers. An applied explicit write taking a grant h
//!   from admin, **as restored** (the highest role since the last explicit write on h, values an
//!   `until` or a self-removal took included), to below puts in question every earlier held
//!   grant-class commit whose path holds h, not dropped and not void (`Rules::audit_held`, as the
//!   seeds); those its list does not name (`listed`) join D, each with its commit's other
//!   grant-class parts on its thing (`Drops::Commit`), and the walk restarts from the earliest. A
//!   self-removal audits nothing. D only grows until a pass adds nothing.
//! - **Each lowering judged once, at its key** (`Rules::self_void`; finding 16): nothing is
//!   exempt from a lowering's drops and no entry of its list is read as absent. A lowering (an
//!   explicit grant write giving below admin at its `ts`) is judged the first time a pass reaches
//!   it holding its role (its path giving admin) and taking its grant
//!   from admin: where its own drops would take its authority (`keeps`: its path's grants read back
//!   along the writes that set them, passing over its own drops) it is **void**; else it applies.
//!   A commit of several grant writes takes effect part by part, each judged with the earlier
//!   ones in effect, a lowering's `keeps` passing over its commit's earlier drops too; no part's
//!   drops or seeds reach its own commit; the pass ends once the commit took effect
//!   (`Rules::commit_drops`).
//!   The verdict stands for the rest of the walk: a restart neither re-judges nor re-audits it,
//!   and an applied lowering applies in every later pass unless a later lowering drops it. One
//!   without its role, or taking nothing, has no verdict and is judged by a later pass. D only
//!   grows: nothing is undropped.
//! - **Content.** A commit on T with path P is valid iff every grant of P gave write just before
//!   its position (the start of its `ts`) and no applied lowering of a grant of P below write is
//!   ordered after it; else iff such a lowering's list names it, a valid addendum by a writer
//!   of T against such a lowering ordered between them lists it (least fixpoint), or P is
//!   re-granted (every grant gives write in the final state, every `until` counted removed) and
//!   the commit is ordered after P's first point: per grant, the first held write giving it write
//!   whose grantor held the right at its key in this reading, applied or dropped (`Regrant`,
//!   `first_by_right`).
//! - **Forks** (spec/permissions.md §5.4). A node's sides filter what it holds: a lowering R
//!   sided against takes out itself; one sided with takes out, whole, what it contests: the
//!   grant writes that took a grant down in the plain walk and that the walk with R's seeds out
//!   does not apply (`contested`, to a fixpoint, all sides together). The plain walk reads what
//!   exists and drops R's other seeds as any lowering's (their re-grant points kept), so siding
//!   with a lowering the plain walk applies takes out nothing. One sided with that the walk does
//!   not apply is void and what it took comes back, all void ones at once, the filter redone
//!   (`Rules::filter`; controls `-commits`, seed commits whole, and `-parts`, seeds into the
//!   walk's drop set).
//! - **Disputes** (`disputes`): an explicit lowering of another holder's grant that exists (no
//!   self-removal or may-grant grant: `Candidates`), with no side, whose side with it changes the
//!   reading. `record` gives every dispute a side; `choose` changes one record.
//! - **Leaves.** A node sees a frontier's leaf for a thing only where its view says so
//!   (`View::leaves`); an entry in a leaf it does not see is not listed for it.
//! - **May-grant and finalizes** (notes/write-path.md §1 G1 to G5). A grant carries a
//!   may-grant flag. A grant write without admin on its path applies as a may-grant grant where it
//!   adds a grant below admin to a holder with none current, every hop of its path giving at least
//!   its role and the last giving admin or carrying the flag; a finalize ends a grant past its
//!   `until`. Neither is explicit: neither audits. A lowering is judged where it takes its grant
//!   down in role or in the flag (`Rules::any_fall`, `Rules::flag_falls`), and drops the writes
//!   whose need there the grant no longer meets (`need`). A lower level is an arrangement: a thing
//!   holding the lower role with the flag, written by the person.
//! - **Purge authors.** A commit states its purge author (an index into [signer, path..]); a
//!   purge request by author P, valid as content along its path, holds the right over the earlier
//!   deltas on its thing naming exactly P where P is on its chain (`purges`).
//! - **Covers.** A compaction snapshot carries content commits; a list naming it names them; a
//!   valid cover's copy of a write shows it whatever the write's own validity (spec/permissions.md
//!   §5.2 Copies, §5.3), so a cover made by a writer not yet holding a removal carries the removed
//!   party's late write for good: the accepted window. `Rules::cover_facts` is the alternative.
//! - **Evidence** (`evidence`): the least set holding a unit's commits and every grant write on
//!   a grant of a held commit's path.
//!
//! `Sim` plays the stolen-node story over that rule (parties, ticks, honest writing and the
//! properties: `Sim::build`, `check`).

use crate::{Rng, Role};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub type Thing = u8;
pub type Id = usize;
pub type Grant = (Thing, Thing);
pub type Set = crate::idset::IdSet;
pub type Key = (u32, Thing, Id);
pub type Things = BTreeSet<Thing>;
/// A grant's value: its role and its `until`.
pub type Val = (Role, Option<u32>);

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Content,
    Grant {
        holder: Thing,
        role: Role,
        until: Option<u32>,
        frontier: BTreeMap<Thing, Set>,
        /// The may-grant flag (notes/write-path.md §1 G1): its holder may add holders up to
        /// its role. An admin grant lets its holder grant every role below admin whatever this says.
        may_grant: bool,
        /// A finalize: a removal carrying no frontier, ending a grant past its `until`
        /// (spec/permissions.md §2).
        finalize: bool,
    },
    /// `removal` names a part of the removal's commit: an addendum is keyed by commit ID
    /// (spec/permissions.md §5.2 Addenda), so it answers every cut that commit makes.
    Addendum { removal: Id, list: Set },
    /// A purge request (spec/commits.md §5 Purge; spec/permissions.md §6): it names
    /// deltas on its thing (`Names`) and drops each it holds a right over (`purges`). Content-class,
    /// judged as a content write along its path.
    Purge { names: Names },
    /// A compaction snapshot of its thing (spec/commits.md §5 Covered), carrying the content
    /// commits on it that showed at its writer. Content-class, judged as a content write along its
    /// path. A list or addendum naming it names what it carries (an own cover).
    Cover { carries: Set },
    /// An un-making of its thing G (`actor.0` false, spec/crypto.md §3 Actors): a closing part
    /// (`World::closes`), as a request destroying G is.
    Close,
}

/// What a purge request names on its thing (spec/wire.md §4 field 8, `PurgeItem`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Names {
    /// `[tid, ak, author]`: the deltas stamped before it whose purge author is exactly this thing.
    Author(Thing),
    /// `[tid, ak]`: every delta stamped before it.
    Aspect,
    /// `[tid, ak, ts, source]`: one delta, stamped before it.
    Commit(Id),
    /// `[tid, created.0]`: the thing's creation (spec/commits.md §5 Destruction): every delta on it,
    /// whatever its `ts`, by the `admin` right alone.
    Destroy,
}

/// Who may purge a delta (spec/commits.md §5 Who and how long), fixed when it is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PurgeBy {
    Admin,
    AuthorOrAdmin,
    Writer,
}

impl Kind {
    /// A purge request by author.
    pub fn purge(author: Thing) -> Kind {
        Kind::Purge { names: Names::Author(author) }
    }
    /// A grant write setting `holder`'s grant to `role`, standing, listing nothing.
    pub fn set(holder: Thing, role: Role) -> Kind {
        Kind::Grant { holder, role, until: None, frontier: BTreeMap::new(), may_grant: false, finalize: false }
    }
    /// A finalize of `holder`'s ended grant.
    pub fn finalize(holder: Thing) -> Kind {
        let mut k = Kind::set(holder, Role::None);
        if let Kind::Grant { finalize, .. } = &mut k {
            *finalize = true;
        }
        k
    }
    /// With the may-grant flag.
    pub fn may_grant(mut self) -> Kind {
        if let Kind::Grant { may_grant, .. } = &mut self {
            *may_grant = true;
        }
        self
    }
    fn with(mut self, f: impl FnOnce(&mut Option<u32>, &mut BTreeMap<Thing, Set>)) -> Kind {
        if let Kind::Grant { until, frontier, .. } = &mut self {
            f(until, frontier);
        }
        self
    }
    pub fn until(self, t: u32) -> Kind {
        self.with(|u, _| *u = Some(t))
    }
    pub fn listing(self, f: BTreeMap<Thing, Set>) -> Kind {
        self.with(|_, l| *l = f)
    }
}

#[derive(Clone, Debug)]
pub struct Commit {
    pub signer: Thing,
    pub ts: u32,
    pub path: Vec<Thing>,
    pub on: Thing,
    pub kind: Kind,
    /// The signing key that signed it (notes/write-path.md, Keys K2).
    pub key: Thing,
    /// What it rests on: its key hop (key, signer), then the grants its stated path uses
    /// (`World::rests`, `World::hops`); empty for bad input.
    rest: Vec<Grant>,
    /// The path names no thing twice.
    well: bool,
    /// A grant write whose path ends at its holder: a self-removal.
    leave: bool,
    /// The purge author: an index into [signer, path..] (notes/write-path.md §1).
    pa: usize,
    /// Who may purge its delta (content only; `Rules::purge_classes` reads it).
    pub purge_by: PurgeBy,
    /// A compaction snapshot marked as its writer's own cover (`Rules::own_cover` reads it).
    pub own: bool,
    /// The commit this part belongs to: the ID of its first part (its own for a commit of one
    /// part). A commit's parts are consecutive in key order (`World::commit`).
    cid: Id,
    /// A part of a commit of several parts one of which sets a grant of the commit's stated path
    /// (`World::group`; read only by the control `Rules::refuse_shapes`).
    own_path: bool,
    /// The member pairs its path marks as joined by their direct grant (`World::push_marked`).
    pub direct: Vec<usize>,
    /// The role a content-class part needs of its path (spec/permissions.md §5.2): write, or admin
    /// for a delta of an admin-only aspect. No generator here writes one needing admin.
    pub needs: Role,
    /// Whether an addendum may vouch for it (spec/permissions.md §5.2 Addenda: a content commit's
    /// delta, its commit carrying no purge request; a request never is, whatever this says).
    pub vouchable: bool,
}

/// Where a re-granted path's writes count from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Regrant {
    /// spec/permissions.md §5.2: the first point the settled walk gave the role.
    FirstApplied,
    /// notes/accounts.md (the collateral grantee): the first grant of each
    /// grant giving the role whose grantor held the right at its key in the reading, dropped or not
    /// (notes/write-path.md §1, Judging content, C2: `first_by_right`).
    FirstByRight,
}

/// How a node records its sides (spec/permissions.md §5.4 Sides): every dispute gets one as soon
/// as it is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sides {
    /// The rule: with its own lowering; with a lowering its reading applied just before an update
    /// brought one of its seed commits of another party (held first); otherwise against. A side is
    /// a per-dispute record: choosing changes that record alone.
    Received,
    /// Control `-no-own`: no side for its own lowering.
    NoOwn,
    /// Control `-no-receipt`: nothing recorded as held first.
    NoReceipt,
    /// Control `-tie`: a lowering and a seed of it arriving in one update count as the lowering
    /// first.
    Tie,
    /// Control `-unapplied`: a held lowering is recorded with whether or not the walk applied it.
    Unapplied,
    /// Variant `-lowered` (rejected: it fails the story, finding 52): held first only where the
    /// walk judged it (it took its hop down there), not where it applied taking nothing.
    Lowered,
    /// Control `-key-own`: a node's own writes are those its key signed, a thief's among them.
    KeyOwn,
    /// Control `-cascade`: choosing a side with a lowering also records against every lowering
    /// that cannot stand beside it (`against`), so switching back leaves those changed.
    Cascade,
}

/// What a side with a lowering takes out (spec/permissions.md §5.4 Filter).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Filter {
    /// The rule: the writes taking its authority by the other side's history stop existing,
    /// whole (`contested`); the plain walk reads what exists and drops its seeds as any lowering's.
    Contested,
    /// Control `-commits`: its seed commits, whole, stop existing (an honest seed it drops loses
    /// its re-grant point: the collateral grantee).
    Commits,
    /// Control `-parts`: its seeds join the walk's drop set part by part, their commits still
    /// held (the trust set).
    Parts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rules {
    pub regrant: Regrant,
    /// Control (notes/write-path.md §1, Rejected): a lowering never puts in question the
    /// grants its own path rests on, read from the held writes, closed (`chain`).
    pub exempt_chain: bool,
    /// An addendum vouches for no commit of its own signer (spec/permissions.md §5.2 Addenda
    /// asks only that its writer holds write on the thing, by any path).
    pub no_own_addendum: bool,
    /// A node sees a frontier's leaf for every thing a grant write it holds as evidence is on,
    /// besides the things it syncs (finding 5).
    pub evidence_leaves: bool,
    /// Honest writing in `Sim` (a policy, not a judging rule): the state-based rule, writing
    /// whenever the node's own walk shows an owed commit it could write named by no addendum of
    /// its own that counts; false, a node answers only the first time its walk applies a removal.
    pub rewrite: bool,
    /// A self-removal of grant h is put in question by a lowering of h like a write through h
    /// (finding 14): else the removed node's backdated leave, which no audit reaches, voids its
    /// own role writes ordered after it.
    pub leave_in_question: bool,
    /// A lowering whose own drops would take its authority is void: it does not apply and drops
    /// nothing (notes/write-path.md §1). False (control `-no-void`): it applies and drops.
    pub self_void: bool,
    /// Reading of the audit: a lowering puts in
    /// question the held writes before it resting on its grant, as a trusted write's seeds do, in
    /// place of the applied ones.
    pub audit_held: bool,
    /// Honest writing in `Sim` (a policy, not a judging rule): a remover names what it had
    /// received in the order received, leaving out a role write with which its own walk no longer
    /// applies the removal.
    pub stands: bool,
    /// Control of `stands`: the writer keeps the role writes in key order, not in the order it
    /// received them.
    pub key_order: bool,
    /// Writing policy, L3's end clause (notes/write-path.md §1): a remover keeps a received
    /// role write only where its own path ends no sooner with it (`writers_keep`). False (control
    /// `-no-end`): only where the removal still applies with it.
    pub own_end: bool,
    /// How a story node records its sides (`Sim::stood`; spec/permissions.md §5.4 Sides).
    pub sides: Sides,
    /// What a side with a lowering takes out (`Filter`).
    pub filter: Filter,
    /// A may-grant grant needs each hop of its path it reads to give admin or carry the flag
    /// (notes/write-path.md §1 G1). False (control `-no-flag`): its role there suffices, so
    /// any writer grants.
    pub flag_check: bool,
    /// The flag is read on every hop of a may-grant grant's path (G1). False (control
    /// `-flag-last`): on its last hop alone, the role on the others, so a flagless writer of a
    /// thing grants on what it administers.
    pub flag_every: bool,
    /// A may-grant grant needs its role on every hop of its path before the last (G1). False
    /// (control `-last-hop`): the last hop alone is read, so a role above the path's minimum
    /// applies.
    pub min_check: bool,
    /// A lowering clearing the flag of its grant (at the same role) takes it down (G5): it is
    /// judged and puts the may-grant grants made by it in question. False (control `-role-falls`):
    /// only a fall in role does.
    pub flag_falls: bool,
    /// A lowering is judged, and audits, when it takes its grant as restored down in role or in
    /// the flag, dropping the writes whose need the grant no longer meets (a may-grant grant falls
    /// with a writer's grant). False (control `-admin-falls`): only a fall from admin is judged.
    pub any_fall: bool,
    /// A purge request holds the author right over a delta only where its own chain ([signer,
    /// path..]) holds the delta's purge author (notes/write-path.md §1, The purge author). False (control `-purge-any-path`): its path giving write on the thing suffices.
    pub purge_chain: bool,
    /// A request by author matches the deltas naming exactly that purge author. False (control
    /// `-purge-contains`): every delta whose chain holds it.
    pub purge_exact: bool,
    /// The variant `-facts`, not the design: a carried write is judged by its own facts (signer,
    /// `ts`, path, ID), a valid cover only standing in for its body, which closes the window a
    /// cover by a writer not yet holding a removal opens but makes every snapshot state those
    /// facts per carried commit. False (the rule, spec/permissions.md §5.2 Copies, §5.3): a valid
    /// cover's copy of a write shows it whatever the write's own validity.
    pub cover_facts: bool,
    /// In a commit of several grant writes, a lowering's `keeps` passes over the drops of the
    /// commit's lowerings applied before it too (spec/commits.md §2). False (control
    /// `-own-drops`): over its own drops alone.
    pub commit_drops: bool,
    /// Which held writes are dispute candidates.
    pub candidates: Candidates,
    /// A candidate whose drops in the reading include another explicit lowering of another
    /// holder's grant (a reach-back candidate) is a dispute also where trusting it beside every
    /// other reach-back candidate changes the reading from trusting those others alone
    /// (notes/write-path.md §1 W10). False (control `-alone`): each candidate is tried
    /// alone, so two that each undo one of two masking lowerings show nothing.
    pub joint: bool,
    /// A commit rests on its key hop (notes/write-path.md, Keys K3): a path's role
    /// reads it, a lowering of the key's grant puts the commit in question. False (control
    /// `-no-key-hop`): the key hop is never read, so a removed key keeps signing.
    pub key_hop: bool,
    /// A trusted write's seeds are the writes resting on its grant whose need there its own value
    /// does not meet, as its audit reads them (a lowering to write keeps the may-grant grants under it).
    /// False (control `-seeds-all`): every unlisted write resting on its grant.
    pub seeds_by_need: bool,
    /// Control (`-refuse-shapes`): a commit of several grant writes carrying a self-removal or a
    /// part on a grant of its own stated path applies nowhere. False (the rule): it is judged part
    /// by part like any (`World::commit`), so a single-use link redemption (a may-grant grant and its
    /// signer's own leave) applies.
    pub refuse_shapes: bool,
    /// How a write putting an end on a standing admin grant (or shortening its end) is judged.
    pub until: Until,
    /// Purge rights by class (spec/permissions.md §6, *taken*): a request holds, over each
    /// delta it names, each member of the delta's purge-by set it holds: `admin` where it is valid
    /// as a delta needing admin along its path, `writer` as one needing write, `author` as one
    /// needing write whose chain holds the delta's purge author; every selector (`Names`) read.
    /// False (`fixed`): the `author` class alone, by author alone, purge-by unread.
    pub purge_classes: bool,
    /// A request reaches the writes a valid cover shows of a commit the node does not hold (spec/
    /// commits.md §5 Purge, Without the header: judged by the facts the cover states, here the
    /// commit's own). False (`fixed`): held deltas alone.
    pub purge_copies: bool,
    /// OPEN-proposed: an addendum vouches for a purge request as for content, by a writer holding
    /// the role the class needs (admin for `admin`). False (*taken*, spec/permissions.md §6 today):
    /// no addendum vouches for one.
    pub purge_addenda: bool,
    /// Variant (`-purge-at-key`, "gone means gone"): a request holds a role iff its path gives it
    /// at its key; no later cut takes the right.
    pub purge_at_key: bool,
    /// A cover marked as its writer's own cover is also valid, where its path gave write just
    /// before it, while an explicit lowering the timeline applies (whatever it takes from its grant
    /// at this node), signed by its writer, ordered at or after it, names it
    /// (spec/permissions.md §5.2 Own cover, *taken*), whatever cuts its path later. False:
    /// judged as any cover.
    pub own_cover: bool,
    /// What a drop takes of the commit it drops a part of (notes/perm-paths.md, Rejected: a
    /// single-use redemption's grant and its leave).
    pub drops: Drops,
    /// How a holder's close is read (spec/permissions.md §1 Close).
    pub close: Close,
    /// What a cut's list (and an addendum against it) keeps of a delta it names (notes/
    /// reference-models.md, evidence 26).
    pub answers: Answers,
}

/// What a cut's list, or a valid addendum against the cut, keeps of a delta it names
/// (spec/permissions.md §5.2 Content).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Answers {
    /// The rule (`fixed`): it answers that cut alone, as a lowering's list exempts from its own
    /// drops alone (§5.1): the delta is valid as if the cuts answering it had not cut it. Per grant
    /// of its path the grant gives the role just before the delta, or its last write before the
    /// delta is a cut answering it with the grant before that cut giving the role at the delta's
    /// `ts`; and every cut of the grant ordered after the delta answers it.
    PerCut,
    /// Control (`-list-any-cut`): one answering cut of the path makes the delta valid, whatever
    /// the path's other cuts took (a later remover of a writer of A lists a write A made through a
    /// thing A had already lost, and revives it).
    AnyCut,
}

/// What a drop (a lowering's audit, a trusted write's seeds) takes of a commit (notes/perm-paths.md, Rejected).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drops {
    /// The rule (`fixed`): a commit's grant-class parts on one thing fall together. A part another
    /// part of its commit on the same thing would be dropped beside (put in question and not
    /// listed) is dropped with it, as a list keeps a commit whole: the redemption's leave falls
    /// with its grant, so the link stays with the redemption the sharer listed.
    Commit,
    /// Control (`-part-drops`): each part alone, by its own need: a redemption whose grant falls
    /// keeps its leave (its need at the link's grant is admin, never met by a read grant), so a
    /// forged earlier redemption the sharer never saw burns the link for the one it saw.
    Part,
}

/// A holder's close (spec/permissions.md §1 Close): its un-making or destruction, a closing part
/// in the walk (or its record's `expires`), after which every grant it holds gives nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Close {
    /// The rule: an applied closing part of G ends every grant G holds, record grants included,
    /// for every part stamped after it, whatever is written on them later; it puts nothing in
    /// question and falls (dropped) as any grant-class part resting on its path.
    #[default]
    Rule,
    /// Control (`-close-off`): a close ends no role (a request destroying G is still judged in the
    /// walk).
    Off,
    /// Control (`-close-not-final`): a grant write on a closed holder's grant applied after the
    /// close gives again.
    NotFinal,
    /// Control (`-close-unfallen`): a closing part is never dropped, so it stands when a removal of
    /// its author not listing it falls on it.
    Unfallen,
}

/// An **end**: a write giving a grant that gives admin at its `ts` a value giving admin until an
/// earlier end (an `until` after its `ts`; the grant standing, or ending later). How it is judged
/// (notes/reference-models.md, paths 38).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Until {
    /// The rule: a grant, no lowering. It applies in a pass only where its path gives admin there.
    Plain,
    /// Variant (`-until-at-key`): a lowering judged at its key (verdict, audit, frontier, dispute
    /// candidate), whose drops are the writes resting on its grant whose need there its value does
    /// not meet at their own `ts`. Every write before it in key order is stamped before the end,
    /// so it drops nothing, seeds nothing and its trust never changes a reading: its one effect is
    /// the verdict, so it applies for good where its author's standing falls later.
    AtKey,
}

/// The dispute candidates (`disputes`): held grant writes of another holder's grant giving it below
/// admin at their `ts`, but finalizes, and of those:
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Candidates {
    /// Every one: self-removals (a holder thing's leave by its member) and may-grant grants included.
    All,
    /// Explicit writes only: no self-removal, and none the walk trusting it applies as a
    /// may-grant grant (neither carries a frontier, so neither is ever trusted).
    Explicit,
}

impl Rules {
    /// The first round's reading of the notes: `fixed` with each fix undone; the findings are its
    /// failures.
    pub fn design() -> Rules {
        Rules {
            regrant: Regrant::FirstApplied,
            no_own_addendum: false,
            evidence_leaves: false,
            rewrite: false,
            leave_in_question: false,
            self_void: false,
            audit_held: false,
            stands: false,
            own_end: false,
            candidates: Candidates::All,
            joint: false,
            seeds_by_need: false,
            drops: Drops::Part,
            answers: Answers::AnyCut,
            ..Rules::fixed()
        }
    }
    /// The design: every fix the notes state, a removal judged in the world its list makes
    /// (notes/write-path.md §1) included.
    pub fn fixed() -> Rules {
        Rules {
            regrant: Regrant::FirstByRight,
            exempt_chain: false,
            no_own_addendum: true,
            evidence_leaves: true,
            rewrite: true,
            leave_in_question: true,
            self_void: true,
            audit_held: true,
            stands: true,
            key_order: false,
            own_end: true,
            sides: Sides::Received,
            filter: Filter::Contested,
            flag_check: true,
            flag_every: true,
            min_check: true,
            flag_falls: true,
            any_fall: true,
            purge_chain: true,
            purge_exact: true,
            cover_facts: false,
            commit_drops: true,
            candidates: Candidates::Explicit,
            joint: true,
            key_hop: true,
            seeds_by_need: true,
            refuse_shapes: false,
            until: Until::Plain,
            purge_classes: false,
            purge_copies: false,
            purge_addenda: false,
            purge_at_key: false,
            own_cover: false,
            drops: Drops::Commit,
            close: Close::Rule,
            answers: Answers::PerCut,
        }
    }
    /// `fixed` with the purge readings the draft takes (spec/permissions.md §5.2 Own
    /// cover, §6; notes/purge-model.md): rights by class, requests reaching copies, own covers
    /// standing with their removal. Off in `fixed` while the walk (osis-perm `paths`) owes them.
    pub fn purging() -> Rules {
        Rules { purge_classes: true, purge_copies: true, own_cover: true, ..Rules::fixed() }
    }
    /// A lowering (`World::lowers`), and under `Until::AtKey` a write giving admin until
    /// an end after its `ts` (`World::ends`): judged where it takes its grant down, a dispute
    /// candidate, carrying a frontier.
    pub fn lowering(&self, w: &World, i: Id) -> Option<Grant> {
        w.lowers(i).or_else(|| if self.until == Until::Plain { None } else { w.ends(i) })
    }
}

/// Signing keys share `Thing`'s numbers in a range of their own (notes/write-path.md,
/// Keys): a key is a value, never a thing; it holds a grant on the thing it signs as (its key
/// hop, a grant like any) and nothing is written on it.
pub const KEYS: Thing = 0x80;

/// The key thing `t`'s record holds where it names no mint admin (K1): its key hop stands at
/// admin from the start. Such a thing takes grant writes as any thing (the hand worlds on T).
pub const fn own_key(t: Thing) -> Thing {
    KEYS | t
}

pub const fn is_key(t: Thing) -> bool {
    t >= KEYS
}

/// The role a value gives at `ts`.
pub fn alive(v: Val, ts: u32) -> Role {
    if v.1.is_some_and(|u| u <= ts) {
        Role::None
    } else {
        v.0
    }
}

#[derive(Clone, Debug, Default)]
pub struct World {
    pub records: Vec<Grant>,
    pub commits: Vec<Commit>,
    /// Each thing's record `expires`: it is destroyed, so closed, there (spec/permissions.md §1
    /// Close: a part stamped at or after it is after the close).
    pub expires: BTreeMap<Thing, u32>,
}

impl World {
    /// Record grants, each admin.
    pub fn new(records: &[Grant]) -> World {
        World { records: records.to_vec(), commits: vec![], expires: BTreeMap::new() }
    }
    /// A commit signed by its signer's own key (`own_key`); its hops are read from its stated path
    /// once, here (`World::rests`).
    pub fn push(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind) -> Id {
        self.push_marked(signer, ts, path, on, kind, &[])
    }
    /// A commit signed by key `key` as `signer` (notes/write-path.md, Keys K2).
    pub fn push_signed(&mut self, key: Thing, signer: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind) -> Id {
        self.put(key, signer, ts, path, on, kind, &[])
    }
    /// `push` with the hops `direct` (by index: hop 0 joins the signer to the first member after
    /// it) marked direct: joined by their direct grant though the first is a mint ancestor of the
    /// second (spec/permissions.md §1 Path, Direct mark; spec/wire.md §4 `marks`). A mark
    /// is allowed only on a hop otherwise read as a descent of two steps or more; on any other
    /// (no record chain between them, a one-step descent whose record grant is the direct grant, a
    /// position past the members) the part applies nowhere, as a member named twice does.
    pub fn push_marked(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind, direct: &[usize]) -> Id {
        self.put(own_key(signer), signer, ts, path, on, kind, direct)
    }
    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, key: Thing, signer: Thing, ts: u32, path: &[Thing], on: Thing, mut kind: Kind, direct: &[usize]) -> Id {
        assert!(is_key(key) && !is_key(signer) && !is_key(on) && !path.iter().any(|&t| is_key(t)), "keys sign; things are signed as, listed and written");
        let mut all = vec![signer];
        all.extend(path);
        // a thing acting as itself (signed as the thing written, nothing listed) states no grant:
        // its key hop alone
        let itself = path.is_empty() && on == signer;
        // the path's end decides the class: a grant write whose path ends at the holder is a
        // self-removal, as is a write by a key on its own key hop, acting as its thing (K4); any
        // other ends at the thing written
        let own_hop = matches!(&kind, Kind::Grant { holder, .. } if itself && *holder == key);
        let leave = own_hop || matches!(&kind, Kind::Grant { holder, .. } if all.last() == Some(holder));
        if !leave && !itself {
            all.push(on);
        }
        // a finalize is a shape (spec/permissions.md §2 Finalize): a frontier-less removal of
        // another holder's grant that is no self-removal; the flag marks only the frontier's absence
        if let Kind::Grant { holder, finalize, .. } = &mut kind {
            *finalize = *finalize && !leave && *holder != signer;
        }
        let marks_ok = direct.iter().all(|&k| k + 1 < all.len() && self.joins(all[k], all[k + 1]).len() >= 2);
        // a grant write whose holder is its target is not applied (spec/permissions.md §1)
        let to_itself = matches!(&kind, Kind::Grant { holder, .. } if *holder == on);
        let well = all.iter().collect::<BTreeSet<_>>().len() == all.len() && marks_ok && !to_itself;
        // a key lowering its own grant is the holder itself: its path has no hop (it rests on
        // the hop it gives up alone, as a self-removal does)
        let rest = if well && !own_hop { self.path_hops(key, &all, direct) } else { vec![] };
        let i = self.commits.len();
        self.commits.push(Commit { signer, key, ts, path: path.to_vec(), on, kind, rest, well, leave, pa: 0, purge_by: PurgeBy::AuthorOrAdmin, own: false, cid: i, own_path: false, direct: direct.to_vec(), needs: Role::Write, vouchable: true });
        i
    }
    /// The hops a path of members `all` (signer first) signed by `key` rests on: the key hop
    /// (key, signer), then each consecutive pair's joining grants, a `direct` one by its direct grant.
    fn path_hops(&self, key: Thing, all: &[Thing], direct: &[usize]) -> Vec<Grant> {
        let joined = all.windows(2).enumerate().flat_map(|(k, p)| if direct.contains(&k) { vec![(p[0], p[1])] } else { self.joins(p[0], p[1]) });
        all.first().map(|&s| (key, s)).into_iter().chain(joined).collect()
    }
    /// One commit of several grant writes on `on` along one path (spec/commits.md §2;
    /// notes/write-path.md W7). Its parts take effect in holder order, but the parts on an
    /// grant the commit's stated path (signer, members, `on`) rests on last, whatever the holders'
    /// order: its final hop (a self-removal of its last thing, as in a single-use link redemption),
    /// the record grant a descent ends with, or its key hop (a key removing itself acting as its
    /// thing). Two
    /// parts on one holder's grant are bad input, applying nowhere (the `roles.0` delta's map keys
    /// would repeat: spec/data-model.md deterministic CBOR).
    pub fn commit(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, parts: Vec<Kind>) -> Vec<Id> {
        self.commit_marked(signer, ts, path, on, parts, &[])
    }
    /// `commit` with the hops `direct` marked direct (`push_marked`).
    pub fn commit_marked(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, parts: Vec<Kind>, direct: &[usize]) -> Vec<Id> {
        self.commit_signed(own_key(signer), signer, ts, path, on, parts, direct)
    }
    /// `commit_marked` signed by key `key`.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_signed(&mut self, key: Thing, signer: Thing, ts: u32, path: &[Thing], on: Thing, mut parts: Vec<Kind>, direct: &[usize]) -> Vec<Id> {
        // the stated path's members, ending at the thing written (acting as itself, the signer)
        let mut all = vec![signer];
        all.extend(path);
        if !(path.is_empty() && on == signer) {
            all.push(on);
        }
        let own = self.path_hops(key, &all, direct);
        parts.sort_by_key(|k| match k {
            Kind::Grant { holder, .. } => (own.contains(&(*holder, on)), *holder),
            _ => panic!("a commit of several parts carries grant writes"),
        });
        let ids: Vec<Id> = parts.into_iter().map(|k| self.put(key, signer, ts, path, on, k, direct)).collect();
        self.group(&ids);
        ids
    }
    /// Makes `ids` (consecutive in key order, as `commit` orders them) one commit.
    pub fn group(&mut self, ids: &[Id]) {
        let cid = ids[0];
        let sets: Vec<Grant> = ids.iter().filter_map(|&i| self.sets(i)).collect();
        let hops: BTreeSet<Grant> = ids.iter().flat_map(|&i| self.rests(i).to_vec()).collect();
        let twice = sets.iter().collect::<BTreeSet<_>>().len() < sets.len();
        let own_path = ids.iter().any(|&i| self.leave(i)) || sets.iter().any(|e| hops.contains(e));
        for &i in ids {
            self.commits[i].cid = cid;
            self.commits[i].own_path = own_path;
            if twice {
                self.commits[i].well = false;
                self.commits[i].rest.clear();
            }
        }
    }
    /// The commit part `i` belongs to.
    pub fn cid(&self, i: Id) -> Id {
        self.commits[i].cid
    }
    /// The number of parts of commit `cid`.
    pub fn parts(&self, cid: Id) -> usize {
        self.commits.iter().filter(|c| c.cid == cid).count()
    }
    /// The parts of commit `cid`.
    pub fn part_ids(&self, cid: Id) -> impl Iterator<Item = Id> + '_ {
        (0..self.commits.len()).filter(move |&i| self.commits[i].cid == cid)
    }
    /// The mint admin of `t`: the holder of its record grant.
    fn mint_of(&self, t: Thing) -> Option<Thing> {
        self.records.iter().find(|e| e.1 == t).map(|e| e.0)
    }
    /// A grant or key hop standing at the start: a record grant (admin), or the key hop of the
    /// key a thing's record holds, which is the thing's own key where it names no mint admin
    /// (notes/write-path.md, Keys K1; admin).
    pub fn is_record(&self, e: Grant) -> bool {
        self.records.contains(&e) || (e.0 == own_key(e.1) && self.mint_of(e.1).is_none())
    }
    /// Every record grant and record key hop a commit rests on or sets.
    fn record_hops(&self) -> BTreeSet<Grant> {
        let used = (0..self.commits.len()).flat_map(|i| self.rests(i).iter().copied().chain(self.sets(i)));
        self.records.iter().copied().chain(used.filter(|&e| self.is_record(e))).collect()
    }
    /// The grants joining consecutive path members `p`, `q`: by descent (the record grants down the
    /// mint chain) where `p` is a mint ancestor of `q`, else their direct grant.
    fn joins(&self, p: Thing, q: Thing) -> Vec<Grant> {
        let mut down = vec![];
        let mut t = q;
        while let Some(m) = self.mint_of(t) {
            down.push((m, t));
            if m == p {
                down.reverse();
                return down;
            }
            if down.len() > self.records.len() {
                break;
            }
            t = m;
        }
        vec![(p, q)]
    }
    pub fn content(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing) -> Id {
        self.push(signer, ts, path, on, Kind::Content)
    }
    /// Content stating `ix` (into [signer, path..]) as its purge author.
    pub fn content_as(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, ix: usize) -> Id {
        let i = self.content(signer, ts, path, on);
        self.authored(i, ix);
        i
    }
    /// `ix` one past the path names the thing written.
    pub fn authored(&mut self, i: Id, ix: usize) {
        assert!(ix <= self.commits[i].path.len() + 1, "a purge author index past the thing written is bad input");
        self.commits[i].pa = ix;
    }
    /// One content commit as the header states it (notes/path-form.md, One path): ONE path
    /// [A1..Ak] and purge-author index for every thing in `on`. A thing that is the path's last
    /// is written along the path ending at it (its part's path is the stated one less that
    /// thing); every other thing is one hop past the path's end. The index reads into
    /// [signer, A1..Ak] for every part, so one naming Ak names, on Ak's own part, the thing
    /// written.
    pub fn stated(&mut self, signer: Thing, ts: u32, path: &[Thing], ix: usize, on: &[Thing]) -> Vec<Id> {
        assert!(ix <= path.len(), "a purge author index past the path is bad input");
        on.iter()
            .map(|&t| {
                let own = if path.last() == Some(&t) { &path[..path.len() - 1] } else { path };
                self.content_as(signer, ts, own, t, ix)
            })
            .collect()
    }
    /// One content commit in the split form (notes/path-form.md, The split form): each thing in
    /// `parts` with its own path, one purge author `author` for the commit, a member of every
    /// thing's members ([signer, A1..Ak, thing]). Its parts are one commit (a list naming it names
    /// them all), each judged along its own path.
    pub fn split(&mut self, signer: Thing, ts: u32, author: Thing, parts: &[(&[Thing], Thing)]) -> Vec<Id> {
        let ids: Vec<Id> = parts
            .iter()
            .map(|&(path, on)| {
                let ix = std::iter::once(signer).chain(path.iter().copied()).chain([on]).position(|m| m == author);
                self.content_as(signer, ts, path, on, ix.expect("the purge author is a member of every thing's path"))
            })
            .collect();
        self.group(&ids);
        ids
    }
    /// A purge request by `author` on `on`, along `path`.
    pub fn purge(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, author: Thing) -> Id {
        self.push(signer, ts, path, on, Kind::purge(author))
    }
    /// A purge request naming `names` on `on`, along `path`.
    pub fn request(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, names: Names) -> Id {
        self.push(signer, ts, path, on, Kind::Purge { names })
    }
    /// Sets who may purge content `i`.
    pub fn set_purge_by(&mut self, i: Id, r: PurgeBy) {
        self.commits[i].purge_by = r;
    }
    /// Marks cover `i` as its writer's own cover.
    pub fn own_cover(&mut self, i: Id) {
        assert!(matches!(self.commits[i].kind, Kind::Cover { .. }), "only a cover is an own cover");
        self.commits[i].own = true;
    }
    /// [signer, path..]: the things a commit acts as.
    pub fn chain(&self, i: Id) -> Vec<Thing> {
        let c = &self.commits[i];
        std::iter::once(c.signer).chain(c.path.iter().copied()).collect()
    }
    /// The thing a commit names as its purge author: of [signer, path..], or the thing written.
    pub fn purge_author(&self, i: Id) -> Thing {
        self.chain(i).get(self.commits[i].pa).copied().unwrap_or(self.commits[i].on)
    }
    /// A frontier listing `ids`, cut per thing.
    pub fn cut(&self, ids: &[Id]) -> BTreeMap<Thing, Set> {
        let mut f: BTreeMap<Thing, Set> = BTreeMap::new();
        for &i in ids {
            f.entry(self.commits[i].on).or_default().insert(i);
        }
        f
    }
    /// A grant write setting `holder`'s grant on `on`, standing; `frontier` is cut per thing.
    pub fn grant(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, holder: Thing, role: Role, frontier: &[Id]) -> Id {
        let f = self.cut(frontier);
        self.push(signer, ts, path, on, Kind::set(holder, role).listing(f))
    }
    /// `grant` with the may-grant flag.
    pub fn grant_flagged(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, holder: Thing, role: Role, frontier: &[Id]) -> Id {
        let f = self.cut(frontier);
        self.push(signer, ts, path, on, Kind::set(holder, role).may_grant().listing(f))
    }
    pub fn addendum(&mut self, signer: Thing, ts: u32, path: &[Thing], on: Thing, removal: Id, list: &[Id]) -> Id {
        self.push(signer, ts, path, on, Kind::Addendum { removal, list: list.iter().copied().collect() })
    }
    pub fn edit(&mut self, i: Id, f: impl FnOnce(Kind) -> Kind) {
        let k = std::mem::replace(&mut self.commits[i].kind, Kind::Content);
        self.commits[i].kind = f(k);
    }
    pub fn set_until(&mut self, i: Id, t: u32) {
        self.edit(i, |k| k.until(t));
    }
    pub fn key(&self, i: Id) -> Key {
        (self.commits[i].ts, self.commits[i].signer, i)
    }
    /// A content-class commit's position: the start of its `ts`.
    pub fn pos(&self, i: Id) -> Key {
        (self.commits[i].ts, 0, 0)
    }
    /// The grants a commit's stated path uses; none for a path naming a thing twice (bad input).
    pub fn hops(&self, i: Id) -> &[Grant] {
        self.commits[i].rest.get(1..).unwrap_or(&[])
    }
    /// What a commit rests on: its key hop (key, signer), then its path's grants (`hops`); none for
    /// bad input and for a key lowering its own grant. A path's role is the minimum over these.
    pub fn rests(&self, i: Id) -> &[Grant] {
        &self.commits[i].rest
    }
    /// The key hop (key, signer) a commit is signed by (Keys K3).
    pub fn key_hop(&self, i: Id) -> Grant {
        (self.commits[i].key, self.commits[i].signer)
    }
    /// A grant write on a key hop (its holder a key; Keys K3).
    pub fn key_write(&self, i: Id) -> bool {
        matches!(&self.commits[i].kind, Kind::Grant { holder, .. } if is_key(*holder))
    }
    /// A path naming no thing twice (else bad input: the commit applies nowhere).
    pub fn well(&self, i: Id) -> bool {
        self.commits[i].well
    }
    /// A self-removal: a grant write whose stated path ends at the holder of the grant it sets.
    pub fn leave(&self, i: Id) -> bool {
        self.commits[i].leave
    }
    /// A part the walk orders: a grant write or a closing part (spec/permissions.md §5.1).
    pub fn grant_class(&self, i: Id) -> bool {
        matches!(self.commits[i].kind, Kind::Grant { .. } | Kind::Close | Kind::Purge { names: Names::Destroy })
    }
    /// A closing part (spec/permissions.md §1 Close): an un-making of its thing, or a request
    /// destroying it; the thing it closes.
    pub fn closes(&self, i: Id) -> Option<Thing> {
        matches!(self.commits[i].kind, Kind::Close | Kind::Purge { names: Names::Destroy }).then_some(self.commits[i].on)
    }
    /// The grant a grant write sets.
    pub fn sets(&self, i: Id) -> Option<Grant> {
        match &self.commits[i].kind {
            Kind::Grant { holder, .. } => Some((*holder, self.commits[i].on)),
            _ => None,
        }
    }
    /// A grant write setting its grant to below admin at its own `ts`, but a finalize (which ends
    /// a grant already ended).
    pub fn lowers(&self, i: Id) -> Option<Grant> {
        match &self.commits[i].kind {
            Kind::Grant { holder, role, until, finalize: false, .. } if alive((*role, *until), self.commits[i].ts) < Role::Admin => Some((*holder, self.commits[i].on)),
            _ => None,
        }
    }
    /// A grant write giving admin until an end after its own `ts` (no self-removal): it lowers
    /// where its grant gave admin ending later, or standing.
    pub fn ends(&self, i: Id) -> Option<Grant> {
        match &self.commits[i].kind {
            Kind::Grant { holder, role: Role::Admin, until: Some(u), finalize: false, .. } if *u > self.commits[i].ts && !self.leave(i) => Some((*holder, self.commits[i].on)),
            _ => None,
        }
    }
    /// `r`'s frontier names `j` (spec/permissions.md §5.1 The list: an entry in thing t's
    /// leaf names its commit's parts on t alone, notes/reference-models.md, evidence 24).
    fn in_frontier(&self, r: Id, j: Id) -> bool {
        self.in_leaves(r, j, None)
    }
    /// `r`'s frontier names `j` in the leaf of `j`'s own thing, where that leaf is one of `leaves`
    /// (None: any leaf): a reader holding one thing's leaf reads it alone.
    fn in_leaves(&self, r: Id, j: Id, leaves: Option<&Things>) -> bool {
        let on = self.commits[j].on;
        match &self.commits[r].kind {
            Kind::Grant { frontier, .. } => leaves.is_none_or(|s| s.contains(&on)) && frontier.get(&on).is_some_and(|l| l.iter().any(|&c| self.names(c, j))),
            _ => false,
        }
    }
    /// A list entry `c` names commit `j`: it is `j`'s commit, or a cover carrying `j`.
    pub fn names(&self, c: Id, j: Id) -> bool {
        self.cid(c) == self.cid(j) || matches!(&self.commits[c].kind, Kind::Cover { carries } if carries.contains(&j))
    }
    /// The honest frontier of a lowering of `grant`: every commit resting on it (through it, or a
    /// self-removal of it) that `received`.
    pub fn through(&self, grant: Grant, received: impl Fn(Id) -> bool) -> Vec<Id> {
        (0..self.commits.len()).filter(|&i| received(i) && (self.rests(i).contains(&grant) || (self.leave(i) && self.sets(i) == Some(grant)))).collect()
    }
}

/// What a node judges from: the commits it holds, the frontier leaves it sees (None: every
/// leaf), and its recorded sides (spec/permissions.md §5.4): the lowerings it sides with and
/// those it sides against.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct View {
    pub held: Set,
    pub leaves: Option<Things>,
    pub with: Set,
    pub against: Set,
    /// Lowerings its reading applied just before an update brought one of their seeds made by
    /// another party (`record`): the side it takes once they are disputes. Read by nothing else.
    pub first: Set,
}

impl View {
    pub fn all(w: &World) -> View {
        View { held: (0..w.commits.len()).collect(), ..View::default() }
    }
    /// Siding with `t` (in place of any sides recorded).
    pub fn siding(mut self, t: &[Id]) -> View {
        self.with = t.iter().copied().collect();
        self.against.clear();
        self
    }
    /// Siding with `r` besides (against it no more).
    pub fn with_also(mut self, r: Id) -> View {
        self.against.remove(&r);
        self.with.insert(r);
        self
    }
    /// Siding against `r` besides (with it no more).
    pub fn against_also(mut self, r: Id) -> View {
        self.with.remove(&r);
        self.against.insert(r);
        self
    }
    /// Whether `r` has a recorded side.
    pub fn sided(&self, r: Id) -> bool {
        self.with.contains(&r) || self.against.contains(&r)
    }
    /// The same commits with no sides or marks: the plain walk's view.
    pub fn plain(&self) -> View {
        View { held: self.held.clone(), leaves: self.leaves.clone(), ..View::default() }
    }
    pub fn without(mut self, drop: &[Id]) -> View {
        for i in drop {
            self.held.remove(i);
        }
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// Grant-class commits the settled walk applies.
    pub applied: Set,
    /// Applied grant writes that lowered their grant.
    pub lowered: Set,
    /// Grant writes the settled walk applies as may-grant grants (G2).
    pub by_flag: Set,
    /// Valid content-class commits.
    pub valid: Set,
    /// Held content a valid purge request holding the right over it names.
    pub purged: Set,
    /// Writes shown only by a valid cover's copy (none under `Rules::cover_facts`).
    pub copied: Set,
    /// Final roles, every `until` counted removed, and the highest role each grant lets its
    /// holder grant by may-grant in the end (`grantable`).
    pub roles: BTreeMap<Grant, Role>,
    pub grantable: BTreeMap<Grant, Role>,
    /// The key hops' final roles, every `until` counted removed (grants like any, kept apart from
    /// `roles` so that map holds things alone).
    pub keys: BTreeMap<Grant, Role>,
    /// The settled walk's grant writes per grant (key, value), and its cuts: the applied explicit
    /// lowerings taking a grant from write or above to below (grant, key), which content judges by.
    pub hist: BTreeMap<Grant, Vec<(Key, Val)>>,
    pub cuts: BTreeSet<(Grant, Key)>,
    /// The settled walk's grant values.
    pub state: BTreeMap<Grant, Val>,
    /// The closed things: per thing the first `ts` after its close and the close's key.
    pub closed: BTreeMap<Thing, (u32, Key)>,
    close: Close,
    /// Addenda vouching (valid, their writer holding write at their key).
    pub vouching: Set,
    pub dropped: Set,
    /// Commits of several parts whose own drops took their path's authority (`Walk::self_taken`).
    pub self_taken: Set,
    /// What dropped each dropped commit: the lowering whose audit did, or (control
    /// `Filter::Parts`) the lowering sided with whose seeds did.
    pub dropper: BTreeMap<Id, Id>,
    /// Lowerings sided with that the walk over what exists does not apply (spec/permissions.md
    /// §5.4 Void).
    pub void: Set,
    /// Held commits that do not exist: the seed commits of each lowering sided with and not
    /// void, and each lowering sided against (spec/permissions.md §5.4 Filter).
    pub filtered: Set,
    /// Lowerings judged void (their own drops would take their authority) and not dropped later.
    pub voided: Set,
    /// Dropped commits whose drop the reading does not justify: the dropper is not applied (or,
    /// for a seed, not trusted and applied), is no explicit lowering ordered after the commit, the
    /// commit does not rest on the grant it lowers, or its list names the commit. Checked from the
    /// reading alone (`unjustified`), apart from how the walk reached it.
    pub stray: Set,
    /// Restarts (one per applying lowering that dropped something, and one per round of void
    /// trusted writes), passes walked, grant-class commits visited from each pass's restart point
    /// on, and setters read by the void checks (`keeps`), over the whole reading.
    pub rounds: u32,
    pub passes: u64,
    pub walked: u64,
    pub checked: u64,
}

impl Reading {
    pub fn role(&self, holder: Thing, target: Thing) -> Role {
        self.roles.get(&(holder, target)).copied().unwrap_or(Role::None)
    }
    /// The role key `k` holds on `t` in the end.
    pub fn key_role(&self, k: Thing, t: Thing) -> Role {
        self.keys.get(&(k, t)).copied().unwrap_or(Role::None)
    }
    /// A commit shows: valid content, or an applied grant-class commit.
    pub fn shows(&self, i: Id) -> bool {
        self.valid.contains(&i) || self.applied.contains(&i) || self.copied.contains(&i)
    }
    /// What users observe of the reading: what each holder can do (its role and
    /// what it may grant in the end, and the role each grant gives at the start of each `ts`, which content
    /// written there rests on, with the cuts) and which content counts (valid, copied, purged).
    /// Which grant-class commits apply is not in it: an applied write changing none of this is
    /// seen by nobody (notes/reference-models.md, paths 33).
    pub fn observed(&self, w: &World) -> Observed {
        let last = w.commits.iter().map(|c| c.ts).max().unwrap_or(0) + 1;
        let grants: BTreeSet<Grant> = self.hist.keys().chain(&w.records).copied().collect();
        let at = |e: Grant, t: u32| {
            let rec = if w.is_record(e) { (Role::Admin, None) } else { (Role::None, None) };
            let last = self.hist.get(&e).and_then(|h| h.iter().rev().find(|(k, _)| k.0 < t));
            if shut(&self.closed, self.close, e, t, last.map(|x| x.0)) {
                return Role::None;
            }
            alive(last.map_or(rec, |x| x.1), t)
        };
        let timeline = grants.into_iter().map(|e| (e, (0..=last).map(|t| at(e, t)).collect::<Vec<Role>>())).filter(|(_, r)| r.iter().any(|&r| r > Role::None)).collect();
        let some = |m: &BTreeMap<Grant, Role>| m.iter().filter(|(_, r)| **r > Role::None).map(|(&e, &r)| (e, r)).collect();
        Observed { roles: some(&self.roles), grantable: some(&self.grantable), keys: self.keys.clone(), timeline, cuts: self.cuts.clone(), valid: self.valid.clone(), copied: self.copied.clone(), purged: self.purged.clone() }
    }
}

/// `Reading::observed`.
#[derive(Clone, Debug, PartialEq)]
pub struct Observed {
    pub roles: BTreeMap<Grant, Role>,
    pub grantable: BTreeMap<Grant, Role>,
    pub keys: BTreeMap<Grant, Role>,
    pub timeline: BTreeMap<Grant, Vec<Role>>,
    pub cuts: BTreeSet<(Grant, Key)>,
    pub valid: Set,
    pub copied: Set,
    pub purged: Set,
}

#[derive(Clone, Debug)]
struct Low {
    id: Id,
    /// An explicit write (it audits, and cuts the content through its grant before it).
    explicit: bool,
    grant: Grant,
    before: Role,
    after: Role,
}

#[derive(Clone, Default)]
struct Pass {
    state: BTreeMap<Grant, Val>,
    /// The grant as restored: the highest role each grant held since the last explicit write on it
    /// (values an `until` or a self-removal took included).
    restored: BTreeMap<Grant, Role>,
    /// Each grant's flag, and what it lets its holder grant as restored (as `restored`, of
    /// `grantable_at`).
    flag: BTreeMap<Grant, bool>,
    rgrant: BTreeMap<Grant, Role>,
    hist: BTreeMap<Grant, Vec<(Key, Val)>>,
    /// Applied grant writes setting a value below the one they replace: a lower role, or the
    /// same role ending sooner.
    reduced: Vec<Id>,
    applied: Vec<Id>,
    /// The applied may-grant grants (attributed to the flag, not to admin: spec/permissions.md
    /// §5.1 step 3, admin first).
    by_flag: Set,
    lows: Vec<Low>,
    /// The record grants and record key hops the world uses (`World::record_hops`), each admin
    /// from the start.
    records: BTreeSet<Grant>,
    /// Per closed thing (`Close`): the first `ts` after its close and the close's key (its record's
    /// `expires` at the start).
    closed: BTreeMap<Thing, (u32, Key)>,
    close: Close,
}

impl Pass {
    fn at(&self, e: Grant, ts: u32) -> Role {
        let last = self.hist.get(&e).and_then(|h| h.last()).map(|x| x.0);
        if self.shut(e, ts, last) {
            return Role::None;
        }
        self.state.get(&e).map_or(Role::None, |&v| alive(v, ts))
    }
    /// Whether grant `e` gives nothing at `ts` for its holder's close, its last write before the
    /// point read being `last` (`Close::NotFinal`: a write after the close gives again).
    fn shut(&self, e: Grant, ts: u32, last: Option<Key>) -> bool {
        shut(&self.closed, self.close, e, ts, last)
    }
    /// What grant `e` lets its holder grant at `ts` (`grantable`).
    fn grantable_at(&self, e: Grant, ts: u32) -> Role {
        grantable(self.at(e, ts), self.flag.get(&e).copied().unwrap_or(false))
    }
}

/// Whether grant `e` gives nothing at `ts` for its holder's close (`Pass::shut`).
fn shut(closed: &BTreeMap<Thing, (u32, Key)>, close: Close, e: Grant, ts: u32, last: Option<Key>) -> bool {
    closed.get(&e.0).is_some_and(|&(from, key)| ts >= from && !(close == Close::NotFinal && last.is_some_and(|k| k > key)))
}

/// The highest role a value lets its holder grant by may-grant, as a hop of a path (G1): every
/// role at admin, its role where it carries the flag, else none.
pub fn grantable(role: Role, flag: bool) -> Role {
    if role == Role::Admin || flag {
        role
    } else {
        Role::None
    }
}

/// What a write needs of one grant of its path: a role there, or (a may-grant grant) that role
/// with the flag there (G1).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Need {
    Role(Role),
    Flag(Role),
}

impl Need {
    /// Met by a grant giving `role` and letting its holder grant `grants` (`grantable`).
    fn met(self, role: Role, grants: Role) -> bool {
        match self {
            Need::Role(r) => role >= r,
            Need::Flag(r) => grants >= r,
        }
    }
}

/// A grant write adding a grant (no self-removal, no finalize): one that may apply as a may-grant grant (G2), with its role. One at admin never does: a path giving may-grant at admin gives
/// admin (G1), so it applies as an explicit write.
pub fn flag_grant(w: &World, i: Id) -> Option<Role> {
    let c = &w.commits[i];
    match &c.kind {
        Kind::Grant { holder, role, until, finalize: false, .. } if !c.leave && alive((*role, *until), c.ts) > Role::None => Some(*role),
        _ => None,
    }
}

/// What write `i` needs of grant `e` (where its path holds `e`; a self-removal of `e` needs admin
/// there): admin, unless it is a may-grant grant (`by_flag`: applied as one, or, for a held write
/// this pass did not apply, one that may), which needs on each hop its role with the flag (G1;
/// `flag_hop`). The key hop is a hop like any: the last where the path has no grant.
fn need(w: &World, rules: &Rules, i: Id, e: Grant, by_flag: bool) -> Need {
    let hops = rest_of(w, rules, i);
    match (by_flag, flag_grant(w, i)) {
        (true, Some(_)) if !reads_hop(rules, hops, e) => Need::Role(Role::None),
        (true, Some(r)) if flag_hop(rules, hops, e) => Need::Flag(r),
        (true, Some(r)) => Need::Role(r),
        _ if matches!(w.commits[i].kind, Kind::Grant { finalize: true, .. }) => Need::Role(Role::Write),
        _ => Need::Role(Role::Admin),
    }
}

/// Whether a may-grant grant along `hops` reads hop `e` at all (G1; `Rules::min_check`: else the
/// last alone).
fn reads_hop(rules: &Rules, hops: &[Grant], e: Grant) -> bool {
    rules.min_check || hops.last() == Some(&e)
}

/// Whether a may-grant grant along `hops` needs hop `e` to let grant its role, not only give it
/// (G1; `Rules::flag_check`, `Rules::flag_every`: else the last alone).
fn flag_hop(rules: &Rules, hops: &[Grant], e: Grant) -> bool {
    rules.flag_check && (rules.flag_every || hops.last() == Some(&e))
}

struct Walk {
    pass: Pass,
    dropped: Set,
    /// Commits of several parts whose path, once the commit took effect in the pass that judged
    /// a part of it, did not keep admin past the drops its parts made there.
    self_taken: Set,
    dropper: BTreeMap<Id, Id>,
    voided: Set,
    /// Grant writes that took a grant down (`Pass::reduced`) in any pass.
    took: Set,
    rounds: u32,
    passes: u64,
    walked: u64,
    checked: u64,
}

/// R's list names `j`: its frontier, in a leaf the node sees.
pub(crate) fn listed(w: &World, v: &View, r: Id, j: Id) -> bool {
    w.in_leaves(r, j, v.leaves.as_ref())
}

/// Control `exempt_chain`: the grants R's own authority rests on, as the held writes give them:
/// those giving admin on a grant of its path, and so on along their paths.
fn chain(w: &World, held: &Set, r: Id) -> Set {
    let mut grants: BTreeSet<Grant> = w.rests(r).iter().copied().collect();
    let mut out = Set::new();
    loop {
        let gives = |j: Id| matches!(&w.commits[j].kind, Kind::Grant { role: Role::Admin, .. });
        let more: Vec<Id> = held.iter().copied().filter(|&j| !out.contains(&j) && w.key(j) < w.key(r) && gives(j) && w.sets(j).is_some_and(|e| grants.contains(&e))).collect();
        if more.is_empty() {
            return out;
        }
        for j in more {
            grants.extend(w.rests(j));
            out.insert(j);
        }
    }
}

/// What a rule reads of what commit `i` rests on: its key hop and its path's grants (`World::rests`),
/// or under the control `-no-key-hop` its path's grants alone.
fn rest_of<'a>(w: &'a World, rules: &Rules, i: Id) -> &'a [Grant] {
    if rules.key_hop {
        w.rests(i)
    } else {
        w.hops(i)
    }
}

/// Whether a lowering of grant `e` puts commit `j` in question: its path holds `e`, or (with
/// `leave_in_question`) it is a self-removal of `e`.
pub(crate) fn rests_on(w: &World, rules: &Rules, j: Id, e: Grant) -> bool {
    rest_of(w, rules, j).contains(&e) || (rules.leave_in_question && w.leave(j) && w.sets(j) == Some(e))
}

/// The parts lowering `r` of grant `e` drops beside `q` (its drops, each unlisted) under
/// `Rules::drops`, of `cands` (the held grant-class parts it may drop: ordered before it, not
/// dropped, not void): under `Commit` (for seeds; the walk's audit reads it in `gone`), every
/// part on the same thing of a commit it drops a part of; under `Part`, none.
fn widen(w: &World, rules: &Rules, v: &View, r: Id, cands: &[Id], q: &Set) -> Set {
    if rules.drops == Drops::Part {
        return Set::new();
    }
    let other = |j: Id| w.cid(j) != w.cid(r) && !q.contains(&j) && !listed(w, v, r, j);
    let cids: BTreeSet<(Id, Thing)> = q.iter().map(|&j| (w.cid(j), w.commits[j].on)).collect();
    cands.iter().copied().filter(|&j| cids.contains(&(w.cid(j), w.commits[j].on)) && other(j)).collect()
}

fn order(w: &World, held: &Set) -> Vec<Id> {
    let mut o: Vec<Id> = held.iter().copied().filter(|&i| w.grant_class(i)).collect();
    o.sort_by_key(|&i| w.key(i));
    o
}

/// A lowering's verdict, given the first time a pass reaches it holding the role (its path
/// giving admin) and taking its grant from admin, as restored, to
/// below; kept for the rest of the walk. One that does not hold the role, or takes nothing (its
/// grant below admin already), has no verdict and is walked like any write: a restart reaching it
/// judges it again.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    Applied,
    /// Its own drops would take its authority: it does not apply and drops nothing.
    Void,
}

/// Whether write `i`, applied in `p`, still holds the right its path needs at its key once the
/// writes `gone` names are dropped: each grant of its path keeps admin (`setter_keeps`). No later
/// write is read and nothing is walked again: the cost is the setters read.
fn keeps(w: &World, rules: &Rules, p: &Pass, gone: &dyn Fn(Id) -> bool, i: Id, memo: &mut BTreeMap<Id, bool>, checked: &mut u64) -> bool {
    if let Some(&k) = memo.get(&i) {
        return k;
    }
    let (key, ts) = (w.key(i), w.commits[i].ts);
    let ok = rest_of(w, rules, i).iter().all(|&e| setter_keeps(w, rules, p, gone, e, key, ts, memo, checked));
    memo.insert(i, ok);
    ok
}

/// Grant `e` read back along the applied writes setting it before `key`, latest first, skipping
/// those gone, grants that do not keep in turn, and self-removals giving admin at `ts` (a
/// self-removal lowers, so it gives admin only where the grant before it did): the first left
/// decides by giving admin at `ts` (a lowering as it stands; a self-removal not giving it
/// refuses), a record grant at the bottom.
#[allow(clippy::too_many_arguments)]
fn setter_keeps(w: &World, rules: &Rules, p: &Pass, gone: &dyn Fn(Id) -> bool, e: Grant, key: Key, ts: u32, memo: &mut BTreeMap<Id, bool>, checked: &mut u64) -> bool {
    let accept = |v: Val| alive(v, ts) == Role::Admin;
    for &(k, v) in p.hist.get(&e).into_iter().flatten().rev().filter(|x| x.0 < key) {
        *checked += 1;
        let j = k.2;
        if gone(j) {
            continue;
        }
        // a self-removal lowers: the grant after it gives admin only where the grant before it did,
        // so one giving it is read through (notes/reference-models.md, paths 43)
        if w.leave(j) {
            if accept(v) {
                continue;
            }
            return false;
        }
        if w.lowers(j).is_some() || keeps(w, rules, p, gone, j, memo, checked) {
            return accept(v);
        }
    }
    w.is_record(e)
}

/// The walk from the seeds `d0` (notes/write-path.md §1): grant-class commits in key
/// order, skipping D. A lowering is judged the first time a pass reaches it holding its role and
/// taking its grant from admin (`Verdict`), and keeps that verdict: in every later pass an applied
/// one applies unjudged and unaudited, a void one is skipped. An applied lowering whose audit drops something adds its drops to D and restarts
/// the walk from the earliest of them, once; the commits before that point replay unchanged and
/// are not counted in `walked`.
fn walk(w: &World, rules: &Rules, v: &View, d0: &Set) -> Walk {
    let order = order(w, &v.held);
    let records = w.record_hops();
    let pos: BTreeMap<Id, usize> = order.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    let mut dropped = d0.clone();
    let mut dropper = BTreeMap::new();
    let mut self_taken = Set::new();
    let mut verdict: BTreeMap<Id, Verdict> = BTreeMap::new();
    let mut took = Set::new();
    let (mut rounds, mut passes, mut walked, mut checked, mut from) = (0, 0, 0, 0, 0);
    loop {
        passes += 1;
        let mut p = Pass { records: records.clone(), close: rules.close, ..Pass::default() };
        if rules.close != Close::Off {
            p.closed = w.expires.iter().map(|(&t, &x)| (t, (x, (x, 0, 0)))).collect();
        }
        for &e in &records {
            p.state.insert(e, (Role::Admin, None));
            p.restored.insert(e, Role::Admin);
            p.rgrant.insert(e, Role::Admin);
        }
        let mut restart = None;
        // the commit taking effect: its ID, the drops its parts made in this pass and its parts
        // judged applied in this pass
        let mut cur: Option<Id> = None;
        let mut cdrops = Set::new();
        let mut judged_here: Vec<Id> = vec![];
        // once a commit has taken effect: the pass ends where its parts dropped something
        // (a restart only where a drop is before `at`, the next commit)
        let mut taken = |p: &Pass, cdrops: &Set, judged_here: &[Id], cid: Id, at: usize| -> Option<usize> {
            if cdrops.is_empty() {
                return None;
            }
            if !judged_here.is_empty() && w.parts(cid) > 1 {
                let gone = |j: Id| cdrops.contains(&j);
                if judged_here.iter().any(|&l| !keeps(w, rules, p, &gone, l, &mut BTreeMap::new(), &mut 0)) {
                    self_taken.insert(cid);
                }
            }
            cdrops.iter().map(|j| pos[j]).min().filter(|&r| r < at)
        };
        for (k, &i) in order.iter().enumerate() {
            let cid = w.cid(i);
            if cur != Some(cid) {
                if let Some(prev) = cur {
                    if let Some(r) = taken(&p, &cdrops, &judged_here, prev, k) {
                        restart = Some(r);
                        break;
                    }
                }
                cur = Some(cid);
                cdrops.clear();
                judged_here.clear();
            }
            if dropped.contains(&i) {
                continue;
            }
            if k >= from {
                walked += 1;
            }
            let c = &w.commits[i];
            let lowering = rules.lowering(w, i).is_some() && !w.leave(i);
            let judged = if lowering { verdict.get(&i).copied() } else { None };
            // how it applies: by admin along its path (or its verdict), as a may-grant grant, or
            // as a finalize (spec/permissions.md §2, along its stated path)
            let mut by_flag = false;
            let mut as_finalize = false;
            match judged {
                // applied for good where it lowers; where its grant as restored in this pass is below
                // its value, in role or flag, it would raise the grant: it applies there only as
                // any write does, by admin along its path (finding 27)
                Some(Verdict::Applied) => {
                    if let Kind::Grant { holder, role, until, may_grant, .. } = &c.kind {
                        let e = (*holder, c.on);
                        let after = alive((*role, *until), c.ts);
                        let raises = after > p.restored.get(&e).copied().unwrap_or(Role::None).max(p.at(e, c.ts))
                            || grantable(after, *may_grant) > p.rgrant.get(&e).copied().unwrap_or(Role::None).max(p.grantable_at(e, c.ts));
                        if raises && !rest_of(w, rules, i).iter().all(|&h| p.at(h, c.ts) == Role::Admin) {
                            continue;
                        }
                    }
                }
                Some(Verdict::Void) => continue,
                None => {
                    if !w.well(i) || (rules.refuse_shapes && w.commits[i].own_path) {
                        continue;
                    }
                    let hops = rest_of(w, rules, i);
                    let path_role = rest_of(w, rules, i).iter().map(|&e| p.at(e, c.ts)).min().unwrap_or(Role::Admin);
                    match &c.kind {
                        Kind::Grant { holder, finalize: true, .. } => {
                            // it ends a grant past its `until`, by a writer holding a role at
                            // least the grant's; else it applies nothing
                            let old = p.state.get(&(*holder, c.on)).copied();
                            let ended = old.is_some_and(|v| v.0 > Role::None && v.1.is_some_and(|u| u <= c.ts));
                            if !(ended && path_role >= old.map_or(Role::None, |v| v.0).max(Role::Write)) {
                                continue;
                            }
                            as_finalize = true;
                        }
                        _ if path_role == Role::Admin => {}
                        Kind::Grant { holder, .. } => {
                            // a may-grant grant (G2): a holder with no current grant, its role
                            // below admin, given by every hop, each giving admin or the flag
                            // (the key hop a hop like any: the last where the path has no grant)
                            let Some(r) = flag_grant(w, i) else { continue };
                            let gives = |e: Grant| if flag_hop(rules, hops, e) { p.grantable_at(e, c.ts) } else { p.at(e, c.ts) };
                            let ok = !hops.is_empty() && hops.iter().all(|&e| !reads_hop(rules, hops, e) || gives(e) >= r);
                            if p.at((*holder, c.on), c.ts) > Role::None || !ok {
                                continue;
                            }
                            by_flag = true;
                        }
                        _ => continue,
                    }
                }
            }
            let Kind::Grant { holder, role, until, may_grant, .. } = &c.kind else {
                // a closing part closes its thing from its point: every grant it holds gives
                // nothing to a part stamped after it (spec/permissions.md §1 Close)
                if let Some(g) = w.closes(i).filter(|_| rules.close != Close::Off) {
                    let at = (c.ts + 1, w.key(i));
                    let x = p.closed.entry(g).or_insert(at);
                    *x = (*x).min(at);
                }
                p.applied.push(i);
                continue;
            };
            let e = (*holder, c.on);
            let new = (*role, *until);
            let leave = w.leave(i);
            // an explicit write: attributed to admin (spec/permissions.md §5.1 step 2); a
            // self-removal, a may-grant grant and a finalize are not, and audit nothing
            let explicit = !leave && !by_flag && !as_finalize;
            let old = p.state.get(&e).copied().unwrap_or((Role::None, None));
            // a self-removal only lowers: it removes the grant, or sets no component (role, flag,
            // `until`) above the grant's
            let old_flag = p.flag.get(&e).copied().unwrap_or(false);
            if leave && new.0 > Role::None && (new.0 > old.0 || (*may_grant && !old_flag) || old.1.is_some_and(|u| new.1.is_none_or(|n| n > u))) {
                continue;
            }
            let restored = p.restored.get(&e).copied().unwrap_or(Role::None).max(p.at(e, c.ts));
            let rgrant = p.rgrant.get(&e).copied().unwrap_or(Role::None).max(p.grantable_at(e, c.ts));
            let (before, after) = (if explicit { restored } else { p.at(e, c.ts) }, alive(new, c.ts));
            let after_grant = grantable(after, *may_grant);
            // an explicit write audits against the grant as restored, once, when judged: where it
            // takes the grant down (`any_fall`: in role or, `flag_falls`, in the flag; else from
            // admin)
            let falls = if rules.any_fall { restored > after || (rules.flag_falls && rgrant > after_grant) } else { restored == Role::Admin && after < Role::Admin };
            // or it puts an end on admin (`Until`): the grant gives admin at its `ts`, standing or
            // ending after the end it sets
            let falls = falls || (rules.until != Until::Plain && explicit && w.ends(i).is_some() && alive(old, c.ts) == Role::Admin && old.1.is_none_or(|o| new.1.is_some_and(|u| u < o)));
            // the value it sets as the write at `t` needs it (`Until::Plain`: as at its own `ts`)
            let at = |t: u32| {
                let a = if rules.until == Until::Plain { after } else { alive(new, t) };
                (a, grantable(a, *may_grant))
            };
            let mut q = vec![];
            if judged.is_none() && explicit && falls {
                let exempt = if rules.exempt_chain { chain(w, &v.held, i) } else { Set::new() };
                // in question: a write resting on the grant whose need there the grant as restored
                // met and its new value does not, of another commit (no list can name its own)
                let alone = |j: Id| {
                    let n = need(w, rules, j, e, p.by_flag.contains(&j) || !p.applied.contains(&j));
                    let (a, ag) = at(w.commits[j].ts);
                    let unfallen = rules.close == Close::Unfallen && w.closes(j).is_some();
                    w.cid(j) != c.cid && rests_on(w, rules, j, e) && !exempt.contains(&j) && !unfallen && !listed(w, v, i, j) && n.met(restored, rgrant) && !n.met(a, ag)
                };
                // `Drops::Commit`: with another part of its commit on its thing, not dropped or void
                let gone = |j: Id| {
                    alone(j)
                        || (rules.drops == Drops::Commit
                            && w.cid(j) != c.cid
                            && w.part_ids(w.cid(j)).any(|x| x != j && w.commits[x].on == w.commits[j].on && !dropped.contains(&x) && verdict.get(&x) != Some(&Verdict::Void) && alone(x)))
                };
                // in question: the applied writes before it (`audit_held`: the held ones not yet
                // dropped or void) resting on its grant
                let before = || -> Vec<Id> {
                    if rules.audit_held {
                        order[..k].iter().copied().filter(|j| !dropped.contains(j) && verdict.get(j) != Some(&Verdict::Void)).collect()
                    } else {
                        p.applied.clone()
                    }
                };
                // void: its drops, with those of its commit's lowerings applied before it
                // (`commit_drops`), would take its authority (read back from the state, before any
                // drop is listed)
                let all_gone = |j: Id| gone(j) || (rules.commit_drops && cdrops.contains(&j));
                if rules.self_void {
                    let mut memo = BTreeMap::new();
                    let kept = keeps(w, rules, &p, &all_gone, i, &mut memo, &mut checked);
                    if !kept {
                        verdict.insert(i, Verdict::Void);
                        continue;
                    }
                }
                let cands = before();
                q = cands.iter().copied().filter(|&j| gone(j)).collect();
                verdict.insert(i, Verdict::Applied);
                judged_here.push(i);
            }
            p.state.insert(e, new);
            p.flag.insert(e, *may_grant);
            // the grant as restored reads each value's role and flag with its `until` disregarded
            let raw_grant = grantable(new.0, *may_grant);
            if explicit {
                p.restored.insert(e, new.0);
                p.rgrant.insert(e, raw_grant);
            } else if by_flag {
                let r = p.restored.entry(e).or_insert(Role::None);
                *r = (*r).max(new.0);
                let r = p.rgrant.entry(e).or_insert(Role::None);
                *r = (*r).max(raw_grant);
                p.by_flag.insert(i);
            }
            p.hist.entry(e).or_default().push((w.key(i), new));
            p.applied.push(i);
            if new.0 < old.0 || (new.0 == old.0 && new.0 > Role::None && new.1.is_some_and(|u| old.1.is_none_or(|o| u < o))) {
                p.reduced.push(i);
            }
            if after < before {
                p.lows.push(Low { id: i, explicit, grant: e, before, after });
            }
            for j in q {
                dropped.insert(j);
                dropper.insert(j, i);
                cdrops.insert(j);
            }
        }
        if restart.is_none() {
            if let Some(prev) = cur {
                restart = taken(&p, &cdrops, &judged_here, prev, order.len());
            }
        }
        took.extend(p.reduced.iter().copied());
        if let Some(r) = restart {
            (from, rounds) = (r, rounds + 1);
            continue;
        }
        let voided = verdict.iter().filter(|(i, x)| **x == Verdict::Void && !dropped.contains(*i)).map(|(i, _)| *i).collect();
        return Walk { pass: p, dropped, dropper, self_taken, voided, took, rounds, passes, walked, checked };
    }
}

/// The seeds of each lowering in `active` (spec/permissions.md §5.4 Seeds): each held
/// grant-class part of another commit ordered before it, resting on its grant, that its list does
/// not name and (`seeds_by_need`) whose need there its value does not meet, with the lowering
/// whose seed it is.
fn seeds(w: &World, rules: &Rules, v: &View, active: &Set) -> BTreeMap<Id, Id> {
    let mut d = BTreeMap::new();
    for &r in active {
        let (Some(h), Kind::Grant { role, until, may_grant, .. }) = (w.sets(r), &w.commits[r].kind) else { continue };
        let after = alive((*role, *until), w.commits[r].ts);
        let exempt = if rules.exempt_chain { chain(w, &v.held, r) } else { Set::new() };
        for &j in &v.held {
            // its value as `j` needs it (`Until::Plain`: as at its own `ts`)
            let a = if rules.until == Until::Plain { after } else { alive((*role, *until), w.commits[j].ts) };
            let n = || need(w, rules, j, h, true);
            let unmet = || !rules.seeds_by_need || !n().met(a, grantable(a, *may_grant));
            let unfallen = rules.close == Close::Unfallen && w.closes(j).is_some();
            if w.grant_class(j) && w.key(j) < w.key(r) && w.cid(j) != w.cid(r) && rests_on(w, rules, j, h) && !exempt.contains(&j) && !unfallen && !listed(w, v, r, j) && unmet() {
                d.entry(j).or_insert(r);
            }
        }
        let cands: Vec<Id> = v.held.iter().copied().filter(|&j| w.grant_class(j) && w.key(j) < w.key(r)).collect();
        let mine: Set = d.iter().filter(|(_, x)| **x == r).map(|(j, _)| *j).collect();
        for j in widen(w, rules, v, r, &cands, &mine) {
            d.entry(j).or_insert(r);
        }
    }
    d
}

fn role_at(w: &World, p: &Pass, e: Grant, pos: Key) -> Role {
    role_at_ts(w, p, e, pos, pos.0)
}

/// Whether a delta along `hops` positioned at `pos`, stamped `ts`, stands for role `r` against the
/// cuts of its path (`cuts`: on its hops, below `r`), `answers` saying which cut its list or an
/// addendum answers (spec/permissions.md §5.2 Content; `Answers`).
#[allow(clippy::too_many_arguments)]
fn stands(w: &World, rules: &Rules, p: &Pass, hops: &[Grant], pos: Key, ts: u32, r: Role, cuts: &[&Low], answers: &dyn Fn(&Low) -> bool) -> bool {
    let after = |l: &&&Low| w.key(l.id) > pos;
    if rules.answers == Answers::AnyCut {
        return (hops.iter().all(|&e| role_at(w, p, e, pos) >= r) && !cuts.iter().any(|l| after(&l))) || cuts.iter().any(|l| answers(l));
    }
    hops.iter().all(|&e| {
        let on = cuts.iter().filter(|l| l.grant == e);
        on.clone().filter(after).all(|l| answers(l))
            && (role_at(w, p, e, pos) >= r || {
                // the grant's last write before the delta, a cut answering it: read as before it
                let last = p.hist.get(&e).and_then(|h| h.iter().rev().find(|(k, _)| *k < pos)).map(|x| x.0);
                last.is_some_and(|k| on.clone().any(|l| w.key(l.id) == k && answers(l)) && role_at_ts(w, p, e, k, ts) >= r)
            })
    })
}

/// The role grant `e` gives just before key `pos`, its `until` read at `ts`.
fn role_at_ts(w: &World, p: &Pass, e: Grant, pos: Key, ts: u32) -> Role {
    let rec = if w.is_record(e) { (Role::Admin, None) } else { (Role::None, None) };
    let last = p.hist.get(&e).and_then(|h| h.iter().rev().find(|(k, _)| *k < pos));
    if p.shut(e, ts, last.map(|x| x.0)) {
        return Role::None;
    }
    alive(last.map_or(rec, |x| x.1), ts)
}

/// The first key after which every grant gives write in the settled walk (KEY0: from the start).
fn first_applied(w: &World, p: &Pass, grants: &[Grant]) -> Option<Key> {
    let mut keys: Vec<Key> = vec![(0, 0, 0)];
    keys.extend(grants.iter().filter_map(|e| p.hist.get(e)).flatten().map(|x| x.0));
    keys.sort();
    keys.into_iter().find(|k| grants.iter().all(|&e| role_at(w, p, e, (k.0, k.1, k.2 + 1)) >= Role::Write))
}

/// Per grant, the key of the first held write giving it `at` or above that its grantor made by
/// right (notes/write-path.md §1, Judging content, C2): no self-removal or finalize, every
/// hop it rests on giving what it needs just before its key in this reading (`p`, each `until`
/// read at its `ts`): admin, or for a write that may apply as a may-grant grant, may-grant at its
/// role by its path (G1). Applied or dropped alike.
fn first_by_right(w: &World, p: &Pass, held: &Set, at: Role) -> BTreeMap<Grant, Key> {
    let records = &p.records;
    let mut first: BTreeMap<Grant, Key> = records.iter().map(|&e| (e, (0, 0, 0))).collect();
    for i in order(w, held) {
        let (Some(e), Kind::Grant { role, finalize, .. }) = (w.sets(i), &w.commits[i].kind) else { continue };
        if !w.well(i) || w.leave(i) || *finalize || *role < at || first.contains_key(&e) {
            continue;
        }
        let key = w.key(i);
        let admin = w.rests(i).iter().all(|&h| role_at(w, p, h, key) == Role::Admin);
        let flagged = flag_grant(w, i).is_some_and(|r| !w.rests(i).is_empty() && w.rests(i).iter().all(|&h| grantable_at(w, p, h, key) >= r));
        if admin || flagged {
            first.insert(e, key);
        }
    }
    first
}

/// What grant `e` lets its holder grant just before `pos` in pass `p`, its `until` read at `pos`'s
/// `ts` (`grantable`).
fn grantable_at(w: &World, p: &Pass, e: Grant, pos: Key) -> Role {
    let rec = if w.is_record(e) { Role::Admin } else { Role::None };
    if p.shut(e, pos.0, p.hist.get(&e).and_then(|h| h.iter().rev().find(|(k, _)| *k < pos)).map(|x| x.0)) {
        return Role::None;
    }
    p.hist.get(&e).and_then(|h| h.iter().rev().find(|(k, _)| *k < pos)).map_or(rec, |&(k, v)| {
        let flag = matches!(w.commits[k.2].kind, Kind::Grant { may_grant: true, .. });
        grantable(alive(v, pos.0), flag)
    })
}

/// The final role of each grant, every `until` counted removed.
fn finals(p: &Pass) -> BTreeMap<Grant, Role> {
    p.state.iter().map(|(&e, &(r, u))| (e, if u.is_some() || p.shut(e, u32::MAX, p.hist.get(&e).and_then(|h| h.last()).map(|x| x.0)) { Role::None } else { r })).collect()
}

/// The commits a node judges: those it holds, and under `Rules::cover_facts` those a held cover
/// carries (judged by the facts the cover states, its body forgotten or never received, where the
/// cover is valid). Under copies a node judges only the commits it holds; a carried one shows by
/// the cover's copy.
fn known(w: &World, rules: &Rules, v: &View) -> Set {
    let mut k = v.held.clone();
    for &c in v.held.iter().filter(|_| rules.cover_facts) {
        if let Kind::Cover { carries } = &w.commits[c].kind {
            k.extend(carries);
        }
    }
    k
}

/// Valid content-class commits, and the addenda among them that vouch.
fn content(w: &World, rules: &Rules, v: &View, p: &Pass) -> (Set, Set) {
    // per role a part needs (write; admin for an admin-only delta), each grant's first point
    let needed: BTreeSet<Role> = v.held.iter().filter(|&&i| !w.grant_class(i)).map(|&i| w.commits[i].needs).chain([Role::Write]).collect();
    let first: BTreeMap<Role, BTreeMap<Grant, Key>> = needed.into_iter().map(|r| (r, first_by_right(w, p, &v.held, r))).collect();
    let fin = finals(p);
    let gives = |a: Id, r: Role| rest_of(w, rules, a).iter().all(|&e| role_at(w, p, e, w.pos(a)) >= r);
    let vouches = |a: Id| gives(a, Role::Write);
    let mut valid = Set::new();
    loop {
        let mut next = Set::new();
        let known = known(w, rules, v);
        for &i in known.iter().filter(|&&i| !w.grant_class(i)) {
            let hops = rest_of(w, rules, i);
            // a write not held is judged by the facts a valid cover carrying it states; carried
            // only by covers that are not valid it counts as never received
            let stated = v.held.contains(&i) || valid.iter().any(|&c| matches!(&w.commits[c].kind, Kind::Cover { carries } if carries.contains(&i)));
            if !w.well(i) || !stated {
                continue;
            }
            let pos = w.pos(i);
            let r = w.commits[i].needs;
            // an own cover stands while an explicit lowering by its writer naming it applies,
            // whatever it takes from its grant where this node holds it, its path having given the
            // role just before it (§5.2 Own cover)
            let lowering = |l: Id| w.lowers(l).is_some() && !w.leave(l) && !p.by_flag.contains(&l);
            if rules.own_cover
                && w.commits[i].own
                && hops.iter().all(|&e| role_at(w, p, e, pos) >= r)
                && p.applied.iter().any(|&l| lowering(l) && w.commits[l].signer == w.commits[i].signer && w.key(l) >= pos && listed(w, v, l, i))
            {
                next.insert(i);
                continue;
            }
            let cuts: Vec<&Low> = p.lows.iter().filter(|l| l.explicit && hops.contains(&l.grant) && l.before >= r && l.after < r).collect();
            // a cut is answered by its own list, or by a valid addendum against it whose path gives
            // the role the delta needs (an addendum vouches for no purge request: spec/permissions.md §6)
            let answers = |l: &Low| {
                listed(w, v, l.id, i)
                    || valid.iter().any(|&a| match &w.commits[a].kind {
                        Kind::Addendum { removal, list } if w.commits[i].vouchable && !matches!(w.commits[i].kind, Kind::Purge { .. }) => {
                            w.commits[a].on == w.commits[i].on
                                && list.iter().any(|&c| w.names(c, i))
                                && !(rules.no_own_addendum && w.commits[a].signer == w.commits[i].signer)
                                && w.cid(l.id) == w.cid(*removal)
                                && w.key(l.id) > pos
                                && w.key(l.id) < w.pos(a)
                                && gives(a, r)
                        }
                        _ => false,
                    })
            };
            let ok = stands(w, rules, p, &hops, pos, w.commits[i].ts, r, &cuts, &answers)
                || (hops.iter().all(|e| fin.get(e).is_some_and(|x| *x >= r)) && {
                    let from = match rules.regrant {
                        Regrant::FirstApplied => first_applied(w, p, &hops),
                        Regrant::FirstByRight => hops.iter().map(|e| first[&r].get(e).copied()).collect::<Option<Vec<Key>>>().and_then(|k| k.into_iter().max()),
                    };
                    from.is_some_and(|k| k == (0, 0, 0) || pos > k)
                });
            if ok {
                next.insert(i);
            }
        }
        if next == valid {
            let vouching = valid.iter().copied().filter(|&a| matches!(w.commits[a].kind, Kind::Addendum { .. }) && vouches(a)).collect();
            return (valid, vouching);
        }
        valid = next;
    }
}

/// The content a valid purge request holds a right over (spec/permissions.md §6). Under
/// `purge_classes` each named delta is judged alone, by the members of its purge-by set the request
/// holds (`holds`); else by the `author` class alone (a request by author P, valid, holds the right
/// over the earlier deltas on its thing whose purge author is exactly P, P on its chain). Under
/// `purge_copies` the writes a valid cover shows of a commit not held (`copied`) are named too.
fn purges(w: &World, rules: &Rules, v: &View, p: &Pass, valid: &Set, copied: &Set) -> Set {
    let mut out = Set::new();
    let mut cands: Set = v.held.iter().copied().filter(|&d| matches!(w.commits[d].kind, Kind::Content)).collect();
    if rules.purge_copies {
        cands.extend(copied.iter().copied().filter(|&d| matches!(w.commits[d].kind, Kind::Content)));
    }
    for &q in &v.held {
        let Kind::Purge { names } = w.commits[q].kind else { continue };
        let (on, ts) = (w.commits[q].on, w.commits[q].ts);
        let named = |d: Id| {
            let c = &w.commits[d];
            c.on == on
                && match names {
                    Names::Author(a) => c.ts < ts && if rules.purge_exact { w.purge_author(d) == a } else { w.chain(d).contains(&a) },
                    Names::Aspect => c.ts < ts,
                    Names::Commit(j) => w.cid(j) == w.cid(d) && c.ts < ts,
                    Names::Destroy => true,
                }
        };
        if !rules.purge_classes {
            let Names::Author(a) = names else { continue };
            if !valid.contains(&q) || (rules.purge_chain && !w.chain(q).contains(&a)) {
                continue;
            }
            out.extend(cands.iter().copied().filter(|&d| named(d)));
            continue;
        }
        let right = right_of(w, rules, v, p, valid, q);
        out.extend(cands.iter().copied().filter(|&d| named(d) && right.over(w, rules, q, d)));
    }
    out
}

/// The roles a content-class part holds as a purge request (spec/permissions.md §6 Holding a
/// role), each judged at its key along its path (`holds`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Right {
    pub admin: bool,
    pub write: bool,
}

impl Right {
    /// Whether part `q`, holding these roles, holds a right over delta `d` (spec/permissions.md §6
    /// The right): `admin` over any; `write` over one purgeable by `writer`, or by
    /// `author_or_admin` where `q`'s chain holds `d`'s purge author.
    pub fn over(self, w: &World, rules: &Rules, q: Id, d: Id) -> bool {
        let on_chain = || !rules.purge_chain || w.chain(q).contains(&w.purge_author(d));
        self.admin
            || (self.write
                && match w.commits[d].purge_by {
                    PurgeBy::Admin => false,
                    PurgeBy::AuthorOrAdmin => on_chain(),
                    PurgeBy::Writer => true,
                })
    }
}

/// `Right` of part `q`: a destruction holds the `admin` right alone (`created.0` is purgeable by
/// admin), where the walk applies it as a closing part (spec/permissions.md §6 Destruction).
fn right_of(w: &World, rules: &Rules, v: &View, p: &Pass, valid: &Set, q: Id) -> Right {
    if w.closes(q).is_some() {
        return Right { admin: p.applied.contains(&q), write: false };
    }
    Right { admin: holds(w, rules, v, p, valid, q, Role::Admin), write: holds(w, rules, v, p, valid, q, Role::Write) }
}

/// Whether request `q` holds role `r` on its thing (spec/permissions.md §6: exactly when a
/// delta of it needing `r`, along its path, at its key would be valid, spec §5.2): it stands
/// against each cut of its path below `r` (`stands`), a cut answered by its list or by a valid
/// addendum by a holder of `r` against it (`purge_addenda`), or the path is re-granted for `r`.
/// Under `purge_at_key` the first clause's role alone.
fn holds(w: &World, rules: &Rules, v: &View, p: &Pass, valid: &Set, q: Id, r: Role) -> bool {
    let hops = rest_of(w, rules, q);
    if !w.well(q) {
        return false;
    }
    let (pos, on) = (w.pos(q), w.commits[q].on);
    let at = hops.iter().all(|&e| role_at(w, p, e, pos) >= r);
    if rules.purge_at_key {
        return at;
    }
    let cuts: Vec<&Low> = p.lows.iter().filter(|l| l.explicit && hops.contains(&l.grant) && l.before >= r && l.after < r).collect();
    let gives = |a: Id| rest_of(w, rules, a).iter().all(|&e| role_at(w, p, e, w.pos(a)) >= r);
    let answers = |l: &Low| {
        listed(w, v, l.id, q)
            || (rules.purge_addenda
                && valid.iter().any(|&a| match &w.commits[a].kind {
                    Kind::Addendum { removal, list } => {
                        w.commits[a].on == on
                            && list.iter().any(|&c| w.names(c, q))
                            && !(rules.no_own_addendum && w.commits[a].signer == w.commits[q].signer)
                            && w.cid(l.id) == w.cid(*removal)
                            && w.key(l.id) > pos
                            && w.key(l.id) < w.pos(a)
                            && gives(a)
                    }
                    _ => false,
                }))
    };
    stands(w, rules, p, &hops, pos, w.commits[q].ts, r, &cuts, &answers)
        || {
            let fin = finals(p);
            let first = first_by_right(w, p, &v.held, r);
            hops.iter().all(|e| fin.get(e).is_some_and(|x| *x >= r))
                && hops.iter().map(|e| first.get(e).copied()).collect::<Option<Vec<Key>>>().and_then(|k| k.into_iter().max()).is_some_and(|k| k == (0, 0, 0) || pos > k)
        }
}

/// Readings kept by `judging_once`: the world it fixes, and per rule set each view's reading.
type Kept = (*const World, HashMap<Rules, HashMap<View, Reading>>);

thread_local! {
    static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

/// Runs `f` with each reading of `w` judged once: within it, `judge` of `w` keeps every reading
/// it makes and answers the same rules and view again from it (`w` is borrowed for the whole
/// call, so it cannot change). A search asks many questions of one fixed world, many alike.
/// Readings of any other world are judged as always; the readings kept before are back after.
/// Inside a call for the same world it runs `f` on that call's readings.
pub fn judging_once<T>(w: &World, f: impl FnOnce() -> T) -> T {
    if KEPT.with(|k| k.borrow().as_ref().is_some_and(|k| std::ptr::eq(k.0, w))) {
        return f();
    }
    struct Restore(Option<Kept>);
    impl Drop for Restore {
        fn drop(&mut self) {
            KEPT.with(|k| *k.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(KEPT.with(|k| k.borrow_mut().replace((w as *const World, HashMap::new()))));
    f()
}

/// A node's reading: a function of the world's rules, what it holds, the leaves it sees and
/// its sides.
pub fn judge(w: &World, rules: &Rules, v: &View) -> Reading {
    let ours = |k: &Kept| std::ptr::eq(k.0, w);
    if let Some(rd) = KEPT.with(|k| k.borrow().as_ref().filter(|k| ours(k)).and_then(|k| k.1.get(rules)?.get(v).cloned())) {
        return rd;
    }
    let rd = judge_afresh(w, rules, v, None);
    KEPT.with(|k| {
        if let Some(k) = k.borrow_mut().as_mut().filter(|k| ours(k)) {
            k.1.entry(*rules).or_default().insert(v.clone(), rd.clone());
        }
    });
    rd
}

/// `judge`, and the roles each held content-class part holds as a purge request (`Right`): what a
/// model with its own naming of deltas (held-model) reads a request's right from.
pub fn judge_rights(w: &World, rules: &Rules, v: &View) -> (Reading, BTreeMap<Id, Right>) {
    let mut rights = BTreeMap::new();
    let rd = judge_afresh(w, rules, v, Some(&mut rights));
    (rd, rights)
}

fn judge_afresh(w: &World, rules: &Rules, v: &View, rights: Option<&mut BTreeMap<Id, Right>>) -> Reading {
    // the filter (spec/permissions.md §5.4): seeds are read over what the node holds less what
    // its sides against take out
    let against: Set = v.against.intersection(&v.held).copied().collect();
    let base = View { held: v.held.difference(&against).copied().collect(), leaves: v.leaves.clone(), ..View::default() };
    let mut active: Set = v.with.iter().copied().filter(|i| base.held.contains(i) && w.sets(*i).is_some()).collect();
    let mut void = Set::new();
    let (mut rounds, mut passes, mut walked, mut checked) = (0, 0, 0, 0);
    loop {
        let d0 = seeds(w, rules, &base, &active);
        // what exists, and the walk's drops to start from
        let (ev, d) = match rules.filter {
            Filter::Contested => {
                // each side's take read over what the others leave, to a fixpoint (one side
                // taking out a lowering can let another's other side take effect)
                let mut gone = against.clone();
                loop {
                    let left = View { held: base.held.difference(&gone).copied().collect(), ..base.clone() };
                    let more: Set = active.iter().flat_map(|&r| contested(w, rules, &left, r)).flat_map(|l| w.part_ids(w.cid(l))).filter(|j| !gone.contains(j)).collect();
                    if more.is_empty() {
                        break (left, Set::new());
                    }
                    gone.extend(more);
                }
            }
            Filter::Commits => {
                let mut gone = against.clone();
                for &j in d0.keys() {
                    gone.extend(w.part_ids(w.cid(j)));
                }
                (View { held: base.held.difference(&gone).copied().collect(), ..base.clone() }, Set::new())
            }
            Filter::Parts => (base.clone(), d0.keys().copied().collect()),
        };
        let wk = walk(w, rules, &ev, &d);
        rounds += wk.rounds;
        passes += wk.passes;
        walked += wk.walked;
        checked += wk.checked;
        let applied: Set = wk.pass.applied.iter().copied().collect();
        // void: every lowering sided with that the walk over what exists does not apply goes at
        // once, and the filter is read again from scratch
        let gone: Vec<Id> = active.iter().copied().filter(|r| !applied.contains(r)).collect();
        if !gone.is_empty() {
            rounds += 1;
            for r in gone {
                active.remove(&r);
                void.insert(r);
            }
            continue;
        }
        let (valid, vouching) = content(w, rules, &ev, &wk.pass);
        let copied = if !rules.cover_facts {
            valid.iter().filter_map(|&c| match &w.commits[c].kind { Kind::Cover { carries } => Some(carries.iter().copied().filter(|j| !valid.contains(j))), _ => None }).flatten().collect()
        } else {
            Set::new()
        };
        let purged = purges(w, rules, &ev, &wk.pass, &valid, &copied);
        if let Some(rights) = rights {
            rights.extend(ev.held.iter().filter(|&&q| !w.grant_class(q) || w.closes(q).is_some()).map(|&q| (q, right_of(w, rules, &ev, &wk.pass, &valid, q))));
        }
        let mut dropper = wk.dropper;
        if rules.filter == Filter::Parts {
            dropper.extend(d0);
        }
        let (keys, fin): (BTreeMap<Grant, Role>, BTreeMap<Grant, Role>) = finals(&wk.pass).into_iter().partition(|(e, _)| is_key(e.0));
        let mut rd = Reading {
            keys: keys.into_iter().filter(|(_, r)| *r > Role::None).collect(),
            lowered: wk.pass.lows.iter().map(|l| l.id).collect(),
            by_flag: wk.pass.by_flag.clone(),
            valid,
            purged,
            copied,
            grantable: fin.iter().map(|(&e, &r)| (e, grantable(r, wk.pass.flag.get(&e).copied().unwrap_or(false)))).collect(),
            roles: fin,
            hist: wk.pass.hist.clone(),
            cuts: wk.pass.lows.iter().filter(|l| l.explicit && l.before >= Role::Write && l.after < Role::Write).map(|l| (l.grant, w.key(l.id))).collect(),
            state: wk.pass.state.clone(),
            closed: wk.pass.closed.clone(),
            close: rules.close,
            vouching,
            applied,
            dropped: wk.dropped,
            self_taken: wk.self_taken,
            dropper,
            void,
            filtered: v.held.difference(&ev.held).copied().collect(),
            voided: wk.voided,
            stray: Set::new(),
            rounds,
            passes,
            walked,
            checked,
        };
        rd.stray = unjustified(w, rules, &View { with: active, ..ev }, &rd);
        return rd;
    }
}

/// The dropped commits whose drop the reading does not justify (`Reading::stray`): read from
/// the reading's applied set, the lowerings sided with (control `Filter::Parts`) and lists alone.
fn unjustified(w: &World, rules: &Rules, v: &View, rd: &Reading) -> Set {
    rd.dropped
        .iter()
        .copied()
        .filter(|&j| {
            let Some(&r) = rd.dropper.get(&j) else { return true };
            let seed = v.with.contains(&r);
            let Some(h) = w.sets(r) else { return true };
            let lowering = seed || (rules.lowering(w, r).is_some() && !w.leave(r));
            !(rd.applied.contains(&r) && lowering && w.key(j) < w.key(r) && rests_on(w, rules, j, h) && !listed(w, v, r, j))
        })
        .collect()
}

/// Disputes (spec/permissions.md §5.4 Dispute): the candidates (`Candidates`: grant writes that
/// exist of another holder's grant giving it below admin at their `ts`, but finalizes; under
/// `Candidates::Explicit` no self-removal and none applied as a may-grant grant where sided with),
/// with no recorded side and a seed among what exists, whose side with them changes the reading
/// (what applies, what is valid, the roles), or (`joint`) a reach-back candidate whose side with
/// it beside the others changes it from the others alone. A lowering that applies but whose
/// reach-back the walk cannot undo (its drops of a lowering that dropped in turn, or of a grant a
/// lowering applied under) changes the reading once sided with and is shown only by this rule
/// (finding 16). A grant at admin is never one: sided with, its seeds would take its holder's
/// earlier writes, so an honest re-grant would be shown.
pub fn disputes(w: &World, rules: &Rules, v: &View) -> Vec<Id> {
    disputes_by(w, rules, v, |t, rd| t.applied != rd.applied || t.valid != rd.valid || t.roles != rd.roles || t.keys != rd.keys)
}

/// `disputes`, with what a candidate's side must change given: `differs(siding with it, the
/// reading)` (osis-perm's walk judges grant-class parts first: what applies and the roles).
pub fn disputes_by(w: &World, rules: &Rules, v: &View, differs: impl Fn(&Reading, &Reading) -> bool) -> Vec<Id> {
    let rd = judge(w, rules, v);
    let explicit = rules.candidates == Candidates::Explicit;
    let exists = View { held: v.held.difference(&rd.filtered).copied().collect(), leaves: v.leaves.clone(), ..View::default() };
    let cands: Vec<Id> = exists
        .held
        .iter()
        .copied()
        .filter(|&r| {
            let Kind::Grant { holder, .. } = &w.commits[r].kind else { return false };
            *holder != w.commits[r].signer
                && rules.lowering(w, r).is_some()
                && !(explicit && w.leave(r))
                && !v.sided(r)
                // sided with, a write with no seeds of its own reads as with no side: the same walk
                && !seeds(w, rules, &exists, &Set::from([r])).is_empty()
        })
        .collect();
    // the reach-back candidates: those whose drops include another candidate-shaped lowering;
    // tried together, each left out in turn (one alone is the plain test)
    let back: Set = if rules.joint { cands.iter().copied().filter(|&r| rd.dropper.iter().any(|(&j, &d)| d == r && candidate(w, rules, j))).collect() } else { Set::new() };
    let siding = |s: &Set| s.iter().fold(v.clone(), |v, &r| v.with_also(r));
    let joint = (back.len() > 1).then(|| judge(w, rules, &siding(&back)));
    let mut out = vec![];
    for r in cands {
        let t = judge(w, rules, &v.clone().with_also(r));
        if explicit && t.by_flag.contains(&r) {
            continue;
        }
        let jointly = || {
            joint.as_ref().is_some_and(|all| back.contains(&r) && !all.by_flag.contains(&r) && differs(all, &judge(w, rules, &siding(&back.iter().copied().filter(|&x| x != r).collect()))))
        };
        if differs(&t, &rd) || jointly() {
            out.push(r);
        }
    }
    out
}

/// A dispute candidate: an explicit lowering of another holder's grant (no self-removal).
pub fn candidate(w: &World, rules: &Rules, r: Id) -> bool {
    rules.lowering(w, r).is_some() && !w.leave(r) && w.sets(r).is_some_and(|h| h.0 != w.commits[r].signer)
}

/// Lowering `l` contests lowering `r`: `r`'s seeds take it, its seeds take `r`, or it is ordered
/// before `r` and lowers a hop of `r`'s own path (where it applies `r` holds no role). The story's
/// oracle of first received reads it, and control `Sides::Cascade`.
pub fn against(w: &World, rules: &Rules, v: &View, r: Id, l: Id) -> bool {
    against_by(w, rules, r, l, &seeds_once(w, rules, v))
}

/// Each lowering's own seeds over `v`'s held set (the writes `seeds` gives it alone), each worked
/// out once however often it is asked (`against_by` over many pairs).
pub fn seeds_once<'a>(w: &'a World, rules: &'a Rules, v: &'a View) -> impl Fn(Id) -> Set + 'a {
    let memo: RefCell<BTreeMap<Id, Set>> = RefCell::default();
    move |x| memo.borrow_mut().entry(x).or_insert_with(|| seeds(w, rules, v, &Set::from([x])).into_keys().collect()).clone()
}

/// `against`, each lowering's seeds read from `seeds_of` (a caller judging many pairs over one
/// view computes each once).
pub fn against_by(w: &World, rules: &Rules, r: Id, l: Id, seeds_of: &dyn Fn(Id) -> Set) -> bool {
    let earlier = w.key(l) < w.key(r) && rules.lowering(w, l).is_some_and(|h| w.rests(r).contains(&h));
    l != r && (earlier || seeds_of(r).contains(&l) || seeds_of(l).contains(&r))
}

/// What siding with `r` takes out (spec/permissions.md §5.4 Contested), over `v`'s held set: each
/// grant write that took a grant down in the plain walk (it applied, in some pass, setting a lower
/// value than the one it replaced: a lower role or an earlier end), ordered before `r` or dropping
/// a write ordered before it, that the walk with `r`'s seeds out (part by part) neither applies nor
/// took a grant down by; to a fixpoint. These are the other side's lowerings: those taking `r`'s
/// authority, and those whose drops the walk keeps after dropping them (finding 16). They leave
/// whole; the plain walk drops `r`'s other seeds as any lowering's (their re-grant points kept), so
/// siding with a lowering the plain walk already applies takes out only such a reach-back.
pub fn contested(w: &World, rules: &Rules, v: &View, r: Id) -> Set {
    let plain = View { held: v.held.clone(), leaves: v.leaves.clone(), ..View::default() };
    let d = seeds(w, rules, &plain, &Set::from([r]));
    if d.is_empty() {
        return Set::new();
    }
    let with = View { held: plain.held.iter().copied().filter(|j| !d.contains_key(j)).collect(), ..plain.clone() };
    let wr = walk(w, rules, &with, &Set::new());
    let ar: Set = wr.pass.applied.into_iter().chain(wr.took).collect();
    // ordered before `r`, or reaching back before it by a drop
    let reaches = |a0: &Walk, l: Id| w.key(l) < w.key(r) || a0.dropper.iter().any(|(&j, &d)| d == l && w.key(j) < w.key(r));
    // to a fixpoint: taking one out can let another take effect (the other side's leave out, its
    // removal of the remover applies)
    let mut out = Set::new();
    loop {
        let gone: Set = out.iter().flat_map(|&l| w.part_ids(w.cid(l))).collect();
        let a0 = walk(w, rules, &View { held: plain.held.difference(&gone).copied().collect(), ..plain.clone() }, &Set::new());
        let took: Vec<Id> = a0.took.iter().copied().filter(|&l| reaches(&a0, l) && !ar.contains(&l) && !out.contains(&l)).collect();
        if took.is_empty() {
            return out;
        }
        out.extend(took);
    }
}

/// The commits siding with `r` takes out, whole: `contested`'s (control `Filter::Commits`: its
/// seed commits), over `v`'s held set less what it sides against.
pub fn taken_by(w: &World, rules: &Rules, v: &View, r: Id) -> Set {
    let base = View { held: v.held.difference(&v.against).copied().collect(), leaves: v.leaves.clone(), ..View::default() };
    let ls = if rules.filter == Filter::Commits { seeds(w, rules, &base, &Set::from([r])).into_keys().collect() } else { contested(w, rules, &base, r) };
    ls.iter().flat_map(|&j| w.part_ids(w.cid(j))).filter(|j| v.held.contains(j)).collect()
}

/// The sides a node records on taking in an update (spec/permissions.md §5.4 Sides): `before` its
/// view before, `now` after (its sides and marks from `before`'s), `arrived` the commits the
/// update brought made by another party, `own` its own lowerings. First the marks: a lowering
/// `before` held and applied (but as a may-grant grant) is held first where `arrived` brings one
/// of its seeds, whether or not it is a dispute yet. Then every dispute gets a side: with its own;
/// with one held first; otherwise against. Recording one may open another, so it runs until none
/// is open. `fiat`: a node with no order records against alone. Controls: `Sides`.
pub fn record(w: &World, rules: &Rules, before: &View, now: View, arrived: &[Id], own: &dyn Fn(Id) -> bool, fiat: bool) -> View {
    let mut v = now;
    let v_now = v.plain();
    let seeds_of = seeds_once(w, rules, &v_now);
    if !fiat && rules.sides != Sides::NoReceipt {
        let rd_before = (rules.sides != Sides::Tie).then(|| judge(w, rules, before));
        // (control `Tie`: a lowering arriving with its seeds counts too)
        let pool = if rules.sides == Sides::Tie { &v.held } else { &before.held };
        let cands: Vec<Id> = pool.iter().copied().filter(|&r| candidate(w, rules, r) && !v.sided(r) && !v.first.contains(&r)).collect();
        for r in cands {
            let late: Vec<Id> = seeds_of(r).into_iter().filter(|j| arrived.contains(j)).collect();
            if late.is_empty() {
                continue;
            }
            // its reading applied it (variant `Lowered`: and it took its hop down there)
            let took = |rd: &Reading| !rd.by_flag.contains(&r) && if rules.sides == Sides::Lowered { rd.lowered.contains(&r) } else { rd.applied.contains(&r) };
            let first = match &rd_before {
                _ if rules.sides == Sides::Unapplied => true,
                Some(rd) => took(rd),
                // control `Tie`: as if the lowering had come an update ahead of the writes
                None => took(&judge(w, rules, &v.clone().without(&late))),
            };
            if first {
                v.first.insert(r);
            }
        }
    }
    for _ in 0..=w.commits.len() {
        let open = disputes(w, rules, &v);
        if open.is_empty() {
            break;
        }
        for r in open {
            let with = !fiat && ((rules.sides != Sides::NoOwn && own(r)) || v.first.contains(&r));
            v = if with { v.with_also(r) } else { v.against_also(r) };
        }
    }
    v
}

/// Choosing the side with lowering `r` (spec/permissions.md §5.4 Choosing): that record alone
/// changes, and the held-first marks of lowerings contesting it go (control `Sides::Cascade`:
/// every lowering sided with that cannot stand beside it is sided against).
pub fn choose(w: &World, rules: &Rules, v: &View, r: Id) -> View {
    let mut out = v.clone();
    let seeds_of = seeds_once(w, rules, v);
    // the choice answers the fight: a held-first mark of a lowering contesting `r` goes
    out.first.retain(|&l| !against_by(w, rules, r, l, &seeds_of));
    if rules.sides == Sides::Cascade {
        for l in v.with.iter().copied().filter(|&l| against_by(w, rules, r, l, &seeds_of)).collect::<Vec<_>>() {
            out = out.against_also(l);
        }
    }
    out.with_also(r)
}

/// When a lowering's own path ends in a reading (notes/write-path.md §1, L3), ordered:
/// `Nothing` (it does not apply, or is void), then any `ts`, then `Never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum End {
    Nothing,
    At(u32),
    Never,
}

/// `end(r)` in reading `rd`, `r` trusted: `Nothing` where `r` does not apply (void included: a
/// trusted write the settled walk does not apply); else the earliest `ts`, at or after `r`'s, at
/// which a hop of `r`'s own stated path stops giving admin (an `until` passing, or a later write
/// setting it below), or `Never` where none does.
pub fn end_of(w: &World, rd: &Reading, r: Id) -> End {
    if !rd.applied.contains(&r) {
        return End::Nothing;
    }
    let ts = w.commits[r].ts;
    let mut first: Option<u32> = None;
    for &e in w.rests(r) {
        let rec = if w.is_record(e) { (Role::Admin, None) } else { (Role::None, None) };
        let h: &[(Key, Val)] = rd.hist.get(&e).map_or(&[], Vec::as_slice);
        let at = |t: u32| alive(h.iter().rev().find(|(k, _)| k.0 <= t).map_or(rec, |x| x.1), t);
        let mut points: Vec<u32> = std::iter::once(ts).chain(h.iter().flat_map(|(k, v)| [Some(k.0), v.1]).flatten()).filter(|&t| t >= ts).collect();
        points.sort_unstable();
        if let Some(t) = points.into_iter().find(|&t| at(t) < Role::Admin) {
            first = Some(first.map_or(t, |f| f.min(t)));
        }
    }
    first.map_or(End::Never, End::At)
}

/// The writers' rule (notes/write-path.md §1, L3) over `base` (what the list names of
/// everything but the grant-class commits resting on the lowered grant) and `classed` (those, in the
/// order received): `end(list)` is the writer's own walk's `end_of` with the lowering listing it.
/// Where the lowering applies with everything named and its path has no end, everything is named;
/// else each grant-class commit is kept iff the lowering applies with it and its end with it is no
/// earlier than without (`own_end`; false, the control `-no-end`: kept iff it applies).
pub fn writers_keep(base: Vec<Id>, classed: &[Id], own_end: bool, mut end: impl FnMut(&[Id]) -> End) -> Vec<Id> {
    let all: Vec<Id> = base.iter().chain(classed).copied().collect();
    let whole = end(&all);
    if whole == End::Never || (!own_end && whole != End::Nothing) {
        return all;
    }
    let mut kept = base;
    let mut now = end(&kept);
    for &c in classed {
        kept.push(c);
        let with = end(&kept);
        if with != End::Nothing && (!own_end || with >= now) {
            now = with;
        } else {
            kept.pop();
        }
    }
    kept
}

/// The evidence closure of `unit` over `avail` (spec/permissions.md §4 Evidence of a commit): the
/// commits in `unit`, the other parts of a held commit on the same thing (a part on another thing
/// is that thing's unit's, with its own path: notes/path-form.md), every available grant write on
/// a grant a held part rests on or one of its grant writes sets.
pub fn evidence(w: &World, unit: &Set, avail: &Set) -> Set {
    let mut s = unit.clone();
    // the grants and (commit, thing) units of what is in so far, grown by what each round adds
    let (mut grants, mut cids): (BTreeSet<Grant>, BTreeSet<(Id, Thing)>) = Default::default();
    let mut more: Vec<Id> = s.iter().copied().collect();
    while !more.is_empty() {
        for &i in &more {
            grants.extend(w.rests(i).iter().copied().chain(w.sets(i)));
            cids.insert((w.cid(i), w.commits[i].on));
        }
        more = avail
            .iter()
            .copied()
            .filter(|i| !s.contains(i))
            .filter(|&i| cids.contains(&(w.cid(i), w.commits[i].on)) || w.sets(i).is_some_and(|e| grants.contains(&e)))
            .collect();
        s.extend(&more);
    }
    s
}

mod close;
pub mod proofs;
mod purge;
pub mod rank;
mod story;
pub use close::{close_check, close_rules, close_run_from, close_world, CStats, CWorld};
pub use purge::*;
pub use story::*;

#[cfg(test)]
mod tests;
