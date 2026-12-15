//! Stated paths, accounts as ordinary things (notes/write-path.md §1-§3,
//! spec/permissions.md §1, spec/validity.md §1, notes/accounts.md): an oracle of those notes,
//! greenfield, sharing nothing with `joint` (whose authority is a maximum over every path).
//! Findings: notes/reference-models.md (roles-model paths). README.md, Paths: what is assumed where the notes are
//! open, sizes, how to run.
//!
//! The rule under test.
//! - **Things and grants.** Keys and things share one namespace; a grant is
//!   (holder, target) with a role and an optional `until`; record grants stand at the start.
//!   Derived epochs are not modelled (a descent of one step is the direct grant).
//! - **Commits.** One author, a `ts`, the thing written (`on`) and a stated path [A1..Ak]: the
//!   commit uses the grants joining [author, A1, .., Ak, on] and no other. Kinds: content, an
//!   grant write (setting a holder's grant on `on`; a lowering carries a frontier, the commits
//!   it names whole), an addendum (plain content naming a removal and commits it vouches for). A commit of several grant writes
//!   on one target (`World::commit`) is one part per write, consecutive in key order, the part on
//!   a grant of its own stated path last.
//! - **Grants in time.** A grant gives its role at `ts` while its `until` is later; a write
//!   giving no role at its own `ts` (none, or an `until` passed) is a removal. A write giving admin
//!   with a later `until` on an untimed admin grant is a grant (`Rules::until`; as a
//!   lowering it fails a required gate either way).
//! - **Hops.** Consecutive members of [author, A1..Ak, end] are joined by descent (the record
//!   grants down the mint chain) where the first is a mint ancestor of the second and the path does
//!   not mark the pair direct (`World::push_marked`), else by their direct grant. The end is the thing written, except for a grant write whose path ends at the
//!   holder of the grant it sets: a **self-removal**, needing admin on the holder (an author
//!   leaving by itself states no hop).
//! - **Walk** (§1 along one path). Grant writes in key order
//!   (`ts`, author, ID), skipping the drop set D. One applies iff every grant of its path gives
//!   admin at its `ts`; a self-removal only lowers. An applied explicit write taking a grant h
//!   from admin, **as restored** (the highest role since the last explicit write on h, values an
//!   `until` or a self-removal took included), to below puts in question every earlier held
//!   grant-class commit whose path holds h, not dropped (`Rules::audit_held`, as the
//!   seeds); those its list does not name (`listed`) join D, each with its commit's other
//!   grant-class parts on its thing (`Drops::Commit`), and the walk restarts from the earliest. A
//!   self-removal audits nothing. D only grows until a pass adds nothing.
//! - **Each lowering applied once, at its key** (`Rules::self_void`; finding 16): nothing is
//!   exempt from a lowering's drops and no entry of its list is read as absent. A lowering (an
//!   explicit grant write giving below admin at its `ts`) is judged where a pass reaches it
//!   holding its role (its path giving admin) and taking its grant
//!   from admin: where its own drops would take its authority (`keeps`: its path's grants read back
//!   along the writes that set them, passing over its own drops) it is **void**; else it applies.
//!   A commit of several grant writes takes effect part by part, each judged with the earlier
//!   ones in effect, a lowering's `keeps` passing over its commit's earlier drops too; no part's
//!   drops or seeds reach its own commit; the pass ends once the commit took effect
//!   (`Rules::commit_drops`).
//!   An applied verdict stands for the rest of the walk: a restart neither re-judges nor
//!   re-audits it, and it applies in every later pass unless a later lowering drops it. A void
//!   one is judged again by a later pass (`Rules::void_again`), and a later lowering puts it in
//!   question as any part. One without its role, or taking nothing, has no verdict and is judged by a
//!   later pass. D only grows: nothing is undropped.
//! - **Content.** A commit on T with path P is valid iff every grant of P gave write just before
//!   its position (the start of its `ts`) and no applied lowering of a grant of P below write is
//!   ordered after it; else iff such a lowering's list names it, a valid addendum by a writer
//!   of T against such a lowering ordered between them lists it (plain content only: addenda are
//!   judged first, as content no addendum vouches for), or P is re-granted (every grant gives
//!   write in the final state, every `until` counted removed) and the commit is ordered after P's
//!   first point: the latest over its grants of the first write the settled walk applies giving
//!   it write (`first_applied`).
//! - **Trust sets.** A trusted lowering R of grant h seeds D with the held grant-class commits
//!   ordered before R whose path holds h, R's list does not name and whose need at h R's value
//!   does not meet (`Rules::seeds_by_need`), no self-removal of h; a trusted write the settled
//!   walk does not apply also takes the self-removals of h it does not name and the walk is
//!   redone (`Rules::leave_by_list`); of those still failing, those it does not apply with the
//!   others untrusted either are void (all of them where none is: `Rules::void_alone`), lose
//!   their seeds, and the walk is redone.
//! - **Forks** (`forks`): a held explicit lowering of another holder's grant (no
//!   self-removal or may-grant grant: `Candidates`), not trusted, whose trust changes the reading.
//! - **May-grant and finalizes** (notes/write-path.md §1 G1 to G5). A grant carries a
//!   may-grant flag. A grant write without admin on its path applies as a may-grant grant where it
//!   adds a grant below admin to a holder with none current, every hop of its path giving at least
//!   its role and the last giving admin or carrying the flag; a finalize ends a grant past its
//!   `until`. Neither is explicit: neither audits. A lowering is judged where it takes its grant
//!   down in role or in the flag (`Rules::any_fall`, `Rules::flag_falls`), and drops the writes
//!   whose need there the grant no longer meets (`need`). A lower level is an arrangement: a thing
//!   holding the lower role with the flag, written by the person.
//! - **Purge authors.** A commit states its purge author (an index into [author, path..]); a
//!   purge request by author P, valid as content along its path, holds the right over the earlier
//!   deltas on its thing naming exactly P where P is on its chain (`purges`).
//! - **Covers.** A compaction snapshot carries content commits; a list naming it names them; a
//!   valid cover's copy of a write shows it whatever the write's own validity (spec/validity.md
//!   §2.6 Copies), so a cover made by a writer not yet holding a removal carries the removed
//!   party's late write for good: the accepted window. `Rules::cover_facts` is the alternative.
//! - **Evidence** (`evidence`): the least set holding a unit's commits and every grant write on
//!   a grant of a held commit's path.
//!
//! `Sim` plays the removed-node story over that rule (parties, ticks, honest writing and the
//! properties: `Sim::build`, `check`); `rotations` is a small keys layer for A's epochs under a
//! standing fork.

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
        frontier: Set,
        /// The may-grant flag (notes/write-path.md §1 G1): its holder may add holders up to
        /// its role. An admin grant lets its holder grant every role below admin whatever this says.
        may_grant: bool,
        /// A finalize: a removal carrying no frontier, ending a grant past its `until`
        /// (spec/permissions.md §2.3).
        finalize: bool,
    },
    /// `removal` names a part of the removal's commit: an addendum is keyed by commit ID
    /// (spec/validity.md §2.3 Addenda), so it answers every cut that commit makes.
    Addendum { removal: Id, list: Set },
    /// A purge request (spec/history.md §8 Purge; spec/history.md §2): it names
    /// deltas on its thing (`Names`) and drops each it holds a right over (`purges`). Content-class,
    /// judged as a content write along its path.
    Purge { names: Names },
    /// A compaction snapshot of its thing (spec/history.md §5 Covered), carrying the content
    /// commits on it that showed at its writer. Content-class, judged as a content write along its
    /// path. A list or addendum naming it names what it carries (an own cover).
    Cover { carries: Set },
    /// An un-making of its thing G (`actor.0` false, spec/keys.md §1 Actors): a closing part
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
    /// `[tid, created.0]`: the thing's creation (spec/history.md §11 Destruction): every delta on it,
    /// whatever its `ts`, by the `admin` right alone.
    Destroy,
}

/// Who may purge a delta (spec/history.md §2), fixed when it is written.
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
    /// A grant write setting `holder`'s grant to `role`, untimed, listing nothing.
    pub fn set(holder: Thing, role: Role) -> Kind {
        Kind::Grant { holder, role, until: None, frontier: Set::new(), may_grant: false, finalize: false }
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
    fn with(mut self, f: impl FnOnce(&mut Option<u32>, &mut Set)) -> Kind {
        if let Kind::Grant { until, frontier, .. } = &mut self {
            f(until, frontier);
        }
        self
    }
    pub fn until(self, t: u32) -> Kind {
        self.with(|u, _| *u = Some(t))
    }
    pub fn listing(self, f: Set) -> Kind {
        self.with(|_, l| *l = f)
    }
}

#[derive(Clone, Debug)]
pub struct Commit {
    pub author: Thing,
    pub ts: u32,
    pub path: Vec<Thing>,
    pub on: Thing,
    pub kind: Kind,
    /// The signing key that signed it (notes/write-path.md, Keys K2).
    pub key: Thing,
    /// What it rests on: its key hop (key, author), then the grants its stated path uses
    /// (`World::rests`, `World::hops`); empty for bad input.
    rest: Vec<Grant>,
    /// The path names no thing twice.
    well: bool,
    /// A grant write whose path ends at its holder: a self-removal.
    leave: bool,
    /// The purge author: an index into [author, path..] (notes/write-path.md §1).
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
}

/// How a node records its sides (notes/write-path.md §1, First received).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sides {
    /// The rule: its own lowerings, each a choice (F1, F4); a lowering its walk applied before a
    /// write that lowering leaves out arrived, where it has no side in that fork yet (F2);
    /// nothing where they came together or the write first (F3); the counter-removal of a
    /// recorded side told (F5).
    Received,
    /// Control `-no-own`: no side for its own lowering.
    NoOwn,
    /// Control `-no-receipt`: nothing recorded on receipt.
    NoReceipt,
    /// Control `-tie`: a lowering and a write it leaves out arriving in one update count as the
    /// lowering first.
    Tie,
    /// Control `-unapplied`: a held lowering is recorded whether or not the walk applied it.
    Unapplied,
    /// Variant `-lowered` (rejected: it fails the story, finding 52): a held lowering is recorded
    /// only where the walk judged it (it took its hop down there), not where it applied taking nothing.
    Lowered,
    /// Control `-both`: a lowering is recorded though one that cannot stand beside it is.
    Both,
    /// Control `-choice-adds`: a choice (a node's own lowering among them) only adds its lowering,
    /// leaving the other side of its forks recorded.
    ChoiceAdds,
    /// Control `-choice-seeds`: a choice drops only the lowerings its seeds take and those whose
    /// seeds take it, not an earlier lowering of a hop of its own path.
    ChoiceSeeds,
    /// Control `-key-own`: a node's own writes are those its key signed, a hostile party's among them.
    KeyOwn,
    /// Control `-untold`: no counter-removal is reported (F5).
    Untold,
    /// Control `-sides-alone`: a side decides only where its trust alone beside the undecided ones
    /// changes the reading (`deciding` without its fallback).
    Alone,
    /// Control `-sides-rest`: a side decides where trusting the rest of the trust set without it
    /// changes the reading (each judged against the others still trusted).
    Rest,
    /// Control `-told-all`: every explicit lowering a recorded lowering's seeds take is reported,
    /// whether or not choosing it would change the reading.
    ToldAll,
    /// Control `-at-fork`: held first judged at fork detection, recording only a lowering that is
    /// an open fork (`forks`) once the update is held.
    AtFork,
    /// Control `-if-changes`: held first records a lowering only where trusting it changes the
    /// reading once the update is held (the reading before applying it, as the rule asks).
    IfChanges,
}

/// What the trust set adds to a node's forks for exclusion (spec/validity.md §5.4 Fork
/// lowerings). None passes `defeat_failures`' `alike` in the story (noted, not failed: counts in
/// README.md, Paths).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Exclusion {
    /// The spec's: the forks the trusted lowerings deciding the reading together (`deciding`)
    /// decide, the open forks (§5.3) of the node trusting none of them that are one or that one
    /// cannot stand beside; and per trusted lowering R, those of the node trusting the rest of
    /// its trust set that are R or that R cannot stand beside. Its residue: an inert side still
    /// decides a fork its trust no longer changes.
    Decides,
    /// Control `-decides-rest`: the second half alone (per trusted lowering, beside the rest). Two
    /// sides taking one seed, or each enough alone, hide each other, leaving their seeds
    /// undefeated.
    DecidesRest,
    /// Control `-decides-bare`: the open forks of the node trusting nothing that are trusted or
    /// that a trusted lowering cannot stand beside. A trusted lowering that is a fork only beside
    /// the rest of the trust set leaves a seed it drops undefeated.
    DecidesBare,
    /// Control `-all-seeds`: each recorded side with every seed signed with authority, whatever
    /// its trust changes. An inert side (held first, its seed dropped whatever the trust set)
    /// defeats an honest lowering.
    AllSeeds,
    /// Control `-dropped`: each recorded side with its seeds signed with authority that apply
    /// with it untrusted and not in the node's reading. A seed an inert side hides as an open
    /// fork goes undefeated there.
    Dropped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rules {
    /// Control (notes/write-path.md §1, Rejected): a lowering never puts in question the
    /// grants its own path rests on, read from the held writes, closed (`chain`).
    pub exempt_chain: bool,
    /// An addendum vouches for no commit of its own author (spec/validity.md §2.3 Addenda
    /// asks only that its writer holds write on the thing, by any path).
    pub no_own_addendum: bool,
    /// Honest writing in `Sim` (a policy, not a judging rule): the state-based rule, writing
    /// whenever the node's own walk shows an owed commit it could write named by no addendum of
    /// its own that counts; false, a node answers only the first time its walk applies a removal.
    pub rewrite: bool,
    /// A self-removal of grant h is put in question by a lowering of h like a write through h
    /// (finding 14): else the removed node's backdated leave, which no audit reaches, voids its
    /// own role writes ordered after it.
    pub leave_in_question: bool,
    /// What a self-removal needs of the grant it lowers (spec/validity.md §1.4).
    pub leave_need: LeaveNeed,
    /// A lowering of h judged in the walk puts in question every self-removal of h ordered
    /// before it, whatever the leave's need (spec/validity.md §1.4): only its list keeps one. A
    /// trusted write takes one as a seed only where the walk fails it (§5.1). False (control
    /// `-leave-by-need`): in question and a seed by the leave's need alone, so a lowered party's
    /// backdated leave undoes what the list keeps, and a lowering after one that lists a leave
    /// takes it as a seed: a fork in an honest history.
    pub leave_by_list: bool,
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
    /// How a story node records its sides (`Sim::sides`; notes/write-path.md §1, First
    /// received).
    pub sides: Sides,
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
    /// A purge request holds the author right over a delta only where its own chain ([author,
    /// path..]) holds the delta's purge author (notes/write-path.md §1, The purge author). False (control `-purge-any-path`): its path giving write on the thing suffices.
    pub purge_chain: bool,
    /// A request by author matches the deltas naming exactly that purge author. False (control
    /// `-purge-contains`): every delta whose chain holds it.
    pub purge_exact: bool,
    /// The variant `-facts`, not the design: a carried write is judged by its own facts (author,
    /// `ts`, path, ID), a valid cover only standing in for its body, which closes the window a
    /// cover by a writer not yet holding a removal opens but makes every snapshot state those
    /// facts per carried commit. False (the rule, spec/validity.md §2.6 Copies): a valid
    /// cover's copy of a write shows it whatever the write's own validity.
    pub cover_facts: bool,
    /// In a commit of several grant writes, a lowering's `keeps` passes over the drops of the
    /// commit's lowerings applied before it too (spec/commits.md §2). False (control
    /// `-own-drops`): over its own drops alone.
    pub commit_drops: bool,
    /// A trusted write the settled walk does not apply is void only where the walk does not apply
    /// it without the other such writes' seeds either (every one of them where none is). False
    /// (control `-void-together`): all of them at once, so a write failing only under another's
    /// seeds loses its own, and an honest removal falls to a void write of the removed party.
    pub void_alone: bool,
    /// A void verdict is not final: a later pass that applies the lowering by admin, taking its
    /// grant down, judges it again (spec/validity.md §1.4), so one voided by a leave or a grant a
    /// later lowering drops applies once that drop is made; a void lowering is put in question as
    /// any part (`a_void_lowering_a_later_lowering_leaves_out_falls`). False (control
    /// `-void-once`): it stays void, shielded from drops, and an honest removal voided by its
    /// author's backdated leave and a re-grant by the removed party's key, the leave dropped by a
    /// later lowering of the author, falls silently at a node trusting nothing (story world
    /// 66445130069).
    pub void_again: bool,
    /// Which held writes are fork candidates.
    pub candidates: Candidates,
    /// A candidate whose drops in the reading include another explicit lowering of another
    /// holder's grant (a reach-back candidate) is a fork also where trusting it beside every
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
    /// author's own leave) applies.
    pub refuse_shapes: bool,
    /// How a write putting an end on an untimed admin grant (or shortening its end) is judged.
    pub until: Until,
    /// Purge rights by class (spec/history.md §2, *taken*): a request holds, over each
    /// delta it names, each member of the delta's purge-by set it holds: `admin` where it is valid
    /// as a delta needing admin along its path, `writer` as one needing write, `author` as one
    /// needing write whose chain holds the delta's purge author; every selector (`Names`) read.
    /// False (`fixed`): the `author` class alone, by author alone, purge-by unread.
    pub purge_classes: bool,
    /// A request reaches the writes a valid cover shows of a commit the node does not hold (spec/history.md
    /// §8 Purge, Without the header: judged by the facts the cover states, here the
    /// commit's own). False (`fixed`): held deltas alone.
    pub purge_copies: bool,
    /// OPEN-proposed: an addendum vouches for a purge request as for content, by a writer holding
    /// the role the class needs (admin for `admin`). False (*taken*, spec/history.md §2 today):
    /// no addendum vouches for one.
    pub purge_addenda: bool,
    /// Variant (`-purge-at-key`, "gone means gone"): a request holds a role iff its path gives it
    /// at its key; no later cut takes the right.
    pub purge_at_key: bool,
    /// A cover marked as its writer's own cover is also valid, where its path gave write just
    /// before it, while an explicit lowering the timeline applies (whatever it takes from its grant
    /// at this node), signed by its writer, ordered at or after it, names it
    /// (spec/validity.md §2.6 Own cover, *taken*), whatever cuts its path later. False:
    /// judged as any cover.
    pub own_cover: bool,
    /// What a drop takes of the commit it drops a part of (notes/perm-paths.md, Rejected: a
    /// single-use redemption's grant and its leave).
    pub drops: Drops,
    /// How a holder's close is read (spec/permissions.md §1.5 Close).
    pub close: Close,
    /// What a cut's list (and an addendum against it) keeps of a delta it names (notes/
    /// reference-models.md, evidence 26).
    pub answers: Answers,
    /// What a recorded side counts as its fork for exclusion.
    pub exclusion: Exclusion,
}

/// What a self-removal needs of the grant it lowers, where `leave_in_question` puts it in question
/// there (spec/validity.md §1.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LeaveNeed {
    /// The rule: more than its own value leaves the holder (a timed value leaves nothing), and
    /// it applies only where the grant meets that just before it (a leave of an absent grant,
    /// or an unchanged rewrite, applies nothing). Under `Rules::leave_by_list` that is all it
    /// decides; else a lowering leaving the holder no more puts it in question and takes it as a
    /// seed, and one leaving more does neither.
    Above,
    /// Control `-leave-admin`: admin, as any write that is no may-grant grant or finalize, and it
    /// applies wherever it does not raise, so a grant again below admin over a leave takes it as
    /// a seed and is a fork.
    Admin,
}

/// What a cut's list, or a valid addendum against the cut, keeps of a delta it names
/// (spec/validity.md §2.1 Content).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Answers {
    /// The rule (`fixed`): it answers that cut and the earlier cuts of the same grant: the delta
    /// is valid as if the cuts answering it had not cut it. Per grant of its path the grant gives
    /// the role just before the delta, or its last write before the delta is a cut answering it
    /// with the grant before that cut giving the role at the delta's `ts`; and every cut of the
    /// grant ordered after the delta answers it. A later cut answers the earlier ones only where
    /// the grant gave the role untimed just before it: it took down a re-grant, under which its
    /// remover read the delta valid (`a_second_cut_answers_the_first_cut_of_its_grant`; after a
    /// leave or a run-out or timed grant it did not: `..._only_after_a_re_grant_it_took_down`).
    PerGrant,
    /// Control (`-list-own-cut`): it answers that cut alone: a write the first cut refused,
    /// re-granted and named by the second cut, is lost to the second cut.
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

/// A holder's close (spec/permissions.md §1.5 Close): its un-making or destruction, a closing part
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

/// A write giving a grant that gives admin at its `ts` a value giving admin until an
/// earlier end (an `until` after its `ts`; the grant untimed, or ending later). How it is judged
/// (notes/reference-models.md, paths 38).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Until {
    /// The rule: a grant, no lowering. It applies in a pass only where its path gives admin there.
    Plain,
    /// Variant (`-until-at-key`): a lowering judged at its key (verdict, audit, frontier, fork
    /// candidate), whose drops are the writes resting on its grant whose need there its value does
    /// not meet at their own `ts`. Every write before it in key order is stamped before the end,
    /// so it drops nothing, seeds nothing and its trust never changes a reading: its one effect is
    /// the verdict, so it applies for good where its author's standing falls later.
    AtKey,
}

/// The fork candidates (`forks`): held grant writes of another holder's grant giving it below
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
            no_own_addendum: false,
            rewrite: false,
            leave_in_question: false,
            leave_by_list: false,
            self_void: false,
            audit_held: false,
            stands: false,
            own_end: false,
            void_alone: false,
            void_again: false,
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
            exempt_chain: false,
            no_own_addendum: true,
            rewrite: true,
            leave_in_question: true,
            leave_need: LeaveNeed::Above,
            leave_by_list: true,
            self_void: true,
            audit_held: true,
            stands: true,
            key_order: false,
            own_end: true,
            sides: Sides::Received,
            flag_check: true,
            flag_every: true,
            min_check: true,
            flag_falls: true,
            any_fall: true,
            purge_chain: true,
            purge_exact: true,
            cover_facts: false,
            commit_drops: true,
            void_alone: true,
            void_again: true,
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
            answers: Answers::PerGrant,
            exclusion: Exclusion::Decides,
        }
    }
    /// `fixed` with the purge readings the draft takes (spec/validity.md §2.6 Own
    /// cover, spec/history.md §2; notes/purge-model.md): rights by class, requests reaching copies, own covers
    /// standing with their removal. Off in `fixed` while the walk (osis-perm `paths`) owes them.
    pub fn purging() -> Rules {
        Rules { purge_classes: true, purge_copies: true, own_cover: true, ..Rules::fixed() }
    }
    /// A lowering (`World::lowers`), and under `Until::AtKey` a write giving admin until
    /// an end after its `ts` (`World::ends`): judged where it takes its grant down, a fork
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

/// A frontier naming the commits of `ids` whole.
pub fn list(ids: &[Id]) -> Set {
    ids.iter().copied().collect()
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
    /// Each thing's record `expires`: it is destroyed, so closed, there (spec/permissions.md §1.5
    /// Close: a part stamped at or after it is after the close).
    pub expires: BTreeMap<Thing, u32>,
}

impl World {
    /// Record grants, each admin.
    pub fn new(records: &[Grant]) -> World {
        World { records: records.to_vec(), commits: vec![], expires: BTreeMap::new() }
    }
    /// A commit signed by its author's own key (`own_key`); its hops are read from its stated path
    /// once, here (`World::rests`).
    pub fn push(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind) -> Id {
        self.push_marked(author, ts, path, on, kind, &[])
    }
    /// A commit signed by key `key` as `author` (notes/write-path.md, Keys K2).
    pub fn push_signed(&mut self, key: Thing, author: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind) -> Id {
        self.put(key, author, ts, path, on, kind, &[])
    }
    /// `push` with the hops `direct` (by index: hop 0 joins the author to the first member after
    /// it) marked direct: joined by their direct grant though the first is a mint ancestor of the
    /// second (spec/permissions.md §1.4 Path, Direct mark; spec/wire.md §4 `marks`). A mark
    /// is allowed only on a hop otherwise read as a descent of two steps or more; on any other
    /// (no record chain between them, a one-step descent whose record grant is the direct grant, a
    /// position past the members) the part applies nowhere, as a member named twice does.
    pub fn push_marked(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind, direct: &[usize]) -> Id {
        self.put(own_key(author), author, ts, path, on, kind, direct)
    }
    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, key: Thing, author: Thing, ts: u32, path: &[Thing], on: Thing, mut kind: Kind, direct: &[usize]) -> Id {
        assert!(is_key(key) && !is_key(author) && !is_key(on) && !path.iter().any(|&t| is_key(t)), "keys sign; things are signed as, listed and written");
        let mut all = vec![author];
        all.extend(path);
        // a thing acting as itself (signed as the thing written, nothing listed) states no grant:
        // its key hop alone
        let itself = path.is_empty() && on == author;
        // the path's end decides the class: a grant write whose path ends at the holder is a
        // self-removal, as is a write by a key on its own key hop, acting as its thing (K4); any
        // other ends at the thing written
        let own_hop = matches!(&kind, Kind::Grant { holder, .. } if itself && *holder == key);
        let leave = own_hop || matches!(&kind, Kind::Grant { holder, .. } if all.last() == Some(holder));
        if !leave && !itself {
            all.push(on);
        }
        // a finalize is a shape (spec/permissions.md §2.3 Finalize): a frontier-less removal of
        // another holder's grant that is no self-removal; the flag marks only the frontier's absence
        if let Kind::Grant { holder, finalize, .. } = &mut kind {
            *finalize = *finalize && !leave && *holder != author;
        }
        let marks_ok = direct.iter().all(|&k| k + 1 < all.len() && self.joins(all[k], all[k + 1]).len() >= 2);
        // a grant write whose holder is its target is not applied (spec/permissions.md §1.1)
        let to_itself = matches!(&kind, Kind::Grant { holder, .. } if *holder == on);
        let well = all.iter().collect::<BTreeSet<_>>().len() == all.len() && marks_ok && !to_itself;
        // a key lowering its own grant is the holder itself: its path has no hop (it rests on
        // the hop it gives up alone, as a self-removal does)
        let rest = if well && !own_hop { self.path_hops(key, &all, direct) } else { vec![] };
        let i = self.commits.len();
        self.commits.push(Commit { author, key, ts, path: path.to_vec(), on, kind, rest, well, leave, pa: 0, purge_by: PurgeBy::AuthorOrAdmin, own: false, cid: i, own_path: false, direct: direct.to_vec() });
        i
    }
    /// The hops a path of members `all` (author first) signed by `key` rests on: the key hop
    /// (key, author), then each consecutive pair's joining grants, a `direct` one by its direct grant.
    fn path_hops(&self, key: Thing, all: &[Thing], direct: &[usize]) -> Vec<Grant> {
        let joined = all.windows(2).enumerate().flat_map(|(k, p)| if direct.contains(&k) { vec![(p[0], p[1])] } else { self.joins(p[0], p[1]) });
        all.first().map(|&s| (key, s)).into_iter().chain(joined).collect()
    }
    /// One commit of several grant writes on `on` along one path (spec/commits.md §2;
    /// notes/write-path.md W7). Its parts take effect in holder order, but the parts on an
    /// grant the commit's stated path (author, members, `on`) rests on last, whatever the holders'
    /// order: its final hop (a self-removal of its last thing, as in a single-use link redemption),
    /// the record grant a descent ends with, or its key hop (a key removing itself acting as its
    /// thing). Two
    /// parts on one holder's grant are bad input, applying nowhere (the `roles.0` delta's map keys
    /// would repeat: spec/data-model.md deterministic CBOR).
    pub fn commit(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, parts: Vec<Kind>) -> Vec<Id> {
        self.commit_marked(author, ts, path, on, parts, &[])
    }
    /// `commit` with the hops `direct` marked direct (`push_marked`).
    pub fn commit_marked(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, parts: Vec<Kind>, direct: &[usize]) -> Vec<Id> {
        self.commit_signed(own_key(author), author, ts, path, on, parts, direct)
    }
    /// `commit_marked` signed by key `key`.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_signed(&mut self, key: Thing, author: Thing, ts: u32, path: &[Thing], on: Thing, mut parts: Vec<Kind>, direct: &[usize]) -> Vec<Id> {
        // the stated path's members, ending at the thing written (acting as itself, the author)
        let mut all = vec![author];
        all.extend(path);
        if !(path.is_empty() && on == author) {
            all.push(on);
        }
        let own = self.path_hops(key, &all, direct);
        parts.sort_by_key(|k| match k {
            Kind::Grant { holder, .. } => (own.contains(&(*holder, on)), *holder),
            _ => panic!("a commit of several parts carries grant writes"),
        });
        let ids: Vec<Id> = parts.into_iter().map(|k| self.put(key, author, ts, path, on, k, direct)).collect();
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
    pub fn content(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing) -> Id {
        self.push(author, ts, path, on, Kind::Content)
    }
    /// Content stating `ix` (into [author, path..]) as its purge author.
    pub fn content_as(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, ix: usize) -> Id {
        let i = self.content(author, ts, path, on);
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
    /// [author, A1..Ak] for every part, so one naming Ak names, on Ak's own part, the thing
    /// written.
    pub fn stated(&mut self, author: Thing, ts: u32, path: &[Thing], ix: usize, on: &[Thing]) -> Vec<Id> {
        assert!(ix <= path.len(), "a purge author index past the path is bad input");
        on.iter()
            .map(|&t| {
                let own = if path.last() == Some(&t) { &path[..path.len() - 1] } else { path };
                self.content_as(author, ts, own, t, ix)
            })
            .collect()
    }
    /// One content commit in the split form (notes/path-form.md, The split form): each thing in
    /// `parts` with its own path, one purge author `purge_author` for the commit, a member of every
    /// thing's members ([purge_author, A1..Ak, thing]). Its parts are one commit (a list naming it names
    /// them all), each judged along its own path.
    pub fn split(&mut self, author: Thing, ts: u32, purge_author: Thing, parts: &[(&[Thing], Thing)]) -> Vec<Id> {
        let ids: Vec<Id> = parts
            .iter()
            .map(|&(path, on)| {
                let ix = std::iter::once(author).chain(path.iter().copied()).chain([on]).position(|m| m == purge_author);
                self.content_as(author, ts, path, on, ix.expect("the purge author is a member of every thing's path"))
            })
            .collect();
        self.group(&ids);
        ids
    }
    /// A purge request by `purge_author` on `on`, along `path`.
    pub fn purge(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, purge_author: Thing) -> Id {
        self.push(author, ts, path, on, Kind::purge(purge_author))
    }
    /// A purge request naming `names` on `on`, along `path`.
    pub fn request(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, names: Names) -> Id {
        self.push(author, ts, path, on, Kind::Purge { names })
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
    /// [author, path..]: the things a commit acts as.
    pub fn chain(&self, i: Id) -> Vec<Thing> {
        let c = &self.commits[i];
        std::iter::once(c.author).chain(c.path.iter().copied()).collect()
    }
    /// The thing a commit names as its purge author: of [author, path..], or the thing written.
    pub fn purge_author(&self, i: Id) -> Thing {
        self.chain(i).get(self.commits[i].pa).copied().unwrap_or(self.commits[i].on)
    }
    /// A grant write setting `holder`'s grant on `on`, untimed, listing `frontier`.
    pub fn grant(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, holder: Thing, role: Role, frontier: &[Id]) -> Id {
        self.push(author, ts, path, on, Kind::set(holder, role).listing(list(frontier)))
    }
    /// `grant` with the may-grant flag.
    pub fn grant_flagged(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, holder: Thing, role: Role, frontier: &[Id]) -> Id {
        self.push(author, ts, path, on, Kind::set(holder, role).may_grant().listing(list(frontier)))
    }
    pub fn addendum(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, removal: Id, list: &[Id]) -> Id {
        self.push(author, ts, path, on, Kind::Addendum { removal, list: list.iter().copied().collect() })
    }
    pub fn edit(&mut self, i: Id, f: impl FnOnce(Kind) -> Kind) {
        let k = std::mem::replace(&mut self.commits[i].kind, Kind::Content);
        self.commits[i].kind = f(k);
    }
    pub fn set_until(&mut self, i: Id, t: u32) {
        self.edit(i, |k| k.until(t));
    }
    pub fn key(&self, i: Id) -> Key {
        (self.commits[i].ts, self.commits[i].author, i)
    }
    /// A content-class commit's position: the start of its `ts`.
    pub fn pos(&self, i: Id) -> Key {
        (self.commits[i].ts, 0, 0)
    }
    /// The grants a commit's stated path uses; none for a path naming a thing twice (bad input).
    pub fn hops(&self, i: Id) -> &[Grant] {
        self.commits[i].rest.get(1..).unwrap_or(&[])
    }
    /// What a commit rests on: its key hop (key, author), then its path's grants (`hops`); none for
    /// bad input and for a key lowering its own grant. A path's role is the minimum over these.
    pub fn rests(&self, i: Id) -> &[Grant] {
        &self.commits[i].rest
    }
    /// The key hop (key, author) a commit is signed by (Keys K3).
    pub fn key_hop(&self, i: Id) -> Grant {
        (self.commits[i].key, self.commits[i].author)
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
    /// A part the walk orders: a grant write or a closing part (spec/validity.md §1.1).
    pub fn grant_class(&self, i: Id) -> bool {
        matches!(self.commits[i].kind, Kind::Grant { .. } | Kind::Close | Kind::Purge { names: Names::Destroy })
    }
    /// A closing part (spec/permissions.md §1.5 Close): an un-making of its thing, or a request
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
    /// where its grant gave admin ending later, or untimed.
    pub fn ends(&self, i: Id) -> Option<Grant> {
        match &self.commits[i].kind {
            Kind::Grant { holder, role: Role::Admin, until: Some(u), finalize: false, .. } if *u > self.commits[i].ts && !self.leave(i) => Some((*holder, self.commits[i].on)),
            _ => None,
        }
    }
    /// `r`'s frontier names `j` (spec/validity.md §1.1 Terms: an entry names its commit whole,
    /// every part on every thing).
    pub(crate) fn in_frontier(&self, r: Id, j: Id) -> bool {
        matches!(&self.commits[r].kind, Kind::Grant { frontier, .. } if frontier.iter().any(|&c| self.names(c, j)))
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

/// What a node judges from: the commits it holds and its trust set (whoever holds a lowering
/// reads its whole list).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct View {
    pub held: Set,
    pub trust: Set,
}

impl View {
    pub fn all(w: &World) -> View {
        View { held: (0..w.commits.len()).collect(), trust: Set::new() }
    }
    pub fn trusting(mut self, t: &[Id]) -> View {
        self.trust = t.iter().copied().collect();
        self
    }
    pub fn trusting_also(mut self, r: Id) -> View {
        self.trust.insert(r);
        self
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
    /// Each held purge request's right (`right_of`).
    pub rights: BTreeMap<Id, Right>,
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
    /// What dropped each dropped commit: the lowering whose audit did, or the trusted write
    /// whose seeds did.
    pub dropper: BTreeMap<Id, Id>,
    /// Trusted writes the settled walk does not apply.
    pub void: Set,
    /// The grant-class parts some pass applied (a superset of `applied`) of any walk the
    /// reading reads: each round under the trust set and each void check (§5.1 Seeds). What
    /// gives (spec/validity.md §4 What gives): a commit none of whose parts is here moves no
    /// pass, so forgetting it reads alike (`forget_moves`).
    pub ever: Set,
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
    applied: Vec<Id>,
    /// The applied may-grant grants (attributed to the flag, not to admin: spec/validity.md
    /// §1.4, admin first).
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
    /// A self-removal's need at the grant it lowers (`LeaveNeed::Above`): more than its own value
    /// gives (a role, or what it lets grant, above).
    Above(Role, Role),
}

impl Need {
    /// Met by a grant giving `role` and letting its holder grant `grants` (`grantable`).
    fn met(self, role: Role, grants: Role) -> bool {
        match self {
            Need::Role(r) => role >= r,
            Need::Flag(r) => grants >= r,
            Need::Above(r, g) => role > r || grants > g,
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
    if let (LeaveNeed::Above, true, Kind::Grant { role, until, may_grant, .. }) = (rules.leave_need, w.leave(i) && w.sets(i) == Some(e) && !hops.contains(&e), &w.commits[i].kind) {
        // what it leaves the holder: a timed value ends, so it leaves nothing
        let u = if until.is_some() { Role::None } else { *role };
        return Need::Above(u, grantable(u, *may_grant && until.is_none()));
    }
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
    /// The grant-class parts some pass applied (`Reading::ever`).
    ever: Set,
    rounds: u32,
    passes: u64,
    walked: u64,
    checked: u64,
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
/// dropped): under `Commit` (for seeds; the walk's audit reads it in `gone`), every
/// part on the same thing of a commit it drops a part of; under `Part`, none.
fn widen(w: &World, rules: &Rules, r: Id, cands: &[Id], q: &Set) -> Set {
    if rules.drops == Drops::Part {
        return Set::new();
    }
    let other = |j: Id| w.cid(j) != w.cid(r) && !q.contains(&j) && !w.in_frontier(r, j);
    let cids: BTreeSet<(Id, Thing)> = q.iter().map(|&j| (w.cid(j), w.commits[j].on)).collect();
    cands.iter().copied().filter(|&j| cids.contains(&(w.cid(j), w.commits[j].on)) && other(j)).collect()
}

fn order(w: &World, held: &Set) -> Vec<Id> {
    let mut o: Vec<Id> = held.iter().copied().filter(|&i| w.grant_class(i)).collect();
    o.sort_by_key(|&i| w.key(i));
    o
}

/// A lowering's verdict, given where a pass reaches it holding the role (its path giving admin)
/// and taking its grant from admin, as restored, to below; an applied one kept for the rest of
/// the walk, a void one judged again by a later pass (`Rules::void_again`). One that does not
/// hold the role, or takes nothing (its grant below admin already), has no verdict and is walked
/// like any write: a restart reaching it judges it again.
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
/// taking its grant from admin (`Verdict`): in every later pass an applied one applies unjudged
/// and unaudited, a void one is judged again (`Rules::void_again`; else skipped). An applied lowering whose audit drops something adds its drops to D and restarts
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
    let mut ever = Set::new();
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
            let judged = if lowering { verdict.get(&i).copied().filter(|v| !(rules.void_again && *v == Verdict::Void)) } else { None };
            // how it applies: by admin along its path (or its verdict), as a may-grant grant, or
            // as a finalize (spec/permissions.md §2.3, along its stated path)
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
                // nothing to a part stamped after it (spec/permissions.md §1.5 Close)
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
            // an explicit write: attributed to admin (spec/validity.md §1.3); a
            // self-removal, a may-grant grant and a finalize are not, and audit nothing
            let explicit = !leave && !by_flag && !as_finalize;
            let old = p.state.get(&e).copied().unwrap_or((Role::None, None));
            // a self-removal only lowers: it removes the grant, or sets no component (role, flag,
            // `until`) above the grant's
            let old_flag = p.flag.get(&e).copied().unwrap_or(false);
            if leave && new.0 > Role::None && (new.0 > old.0 || (*may_grant && !old_flag) || old.1.is_some_and(|u| new.1.is_none_or(|n| n > u))) {
                continue;
            }
            // `LeaveNeed::Above`: it applies only where the grant gives more than it leaves
            if leave && rules.leave_need == LeaveNeed::Above && !need(w, rules, i, e, false).met(p.at(e, c.ts), p.grantable_at(e, c.ts)) {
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
            // or it puts an end on admin (`Until`): the grant gives admin at its `ts`, untimed or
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
                // (`leave_by_list`: every self-removal of the grant, whatever its need: only the
                // list keeps one)
                let alone = |j: Id| {
                    let n = need(w, rules, j, e, p.by_flag.contains(&j) || !p.applied.contains(&j));
                    let (a, ag) = at(w.commits[j].ts);
                    let unfallen = rules.close == Close::Unfallen && w.closes(j).is_some();
                    let by_list = rules.leave_by_list && rules.leave_in_question && w.leave(j) && w.sets(j) == Some(e);
                    w.cid(j) != c.cid && rests_on(w, rules, j, e) && !exempt.contains(&j) && !unfallen && !w.in_frontier(i, j) && (by_list || (n.met(restored, rgrant) && !n.met(a, ag)))
                };
                // `Drops::Commit`: with another part of its commit on its thing, not dropped (nor void,
                // under `-void-once`)
                let gone = |j: Id| {
                    alone(j)
                        || (rules.drops == Drops::Commit
                            && w.cid(j) != c.cid
                            && w.part_ids(w.cid(j)).any(|x| x != j && w.commits[x].on == w.commits[j].on && !dropped.contains(&x) && (rules.void_again || verdict.get(&x) != Some(&Verdict::Void)) && alone(x)))
                };
                // in question: the applied writes before it (`audit_held`: the held ones not yet
                // dropped, nor void under `-void-once`) resting on its grant
                let before = || -> Vec<Id> {
                    if rules.audit_held {
                        order[..k].iter().copied().filter(|j| !dropped.contains(j) && (rules.void_again || verdict.get(j) != Some(&Verdict::Void))).collect()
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
        ever.extend(p.applied.iter().copied());
        if let Some(r) = restart {
            (from, rounds) = (r, rounds + 1);
            continue;
        }
        let voided = verdict.iter().filter(|(i, x)| **x == Verdict::Void && !dropped.contains(*i)).map(|(i, _)| *i).collect();
        return Walk { pass: p, dropped, dropper, self_taken, voided, ever, rounds, passes, walked, checked };
    }
}

/// A trusted write's seeds: each held grant-class commit ordered before it, resting on its grant,
/// that its list does not name and (`seeds_by_need`) whose need there its value does not meet,
/// with the trusted write that drops it.
fn seeds(w: &World, rules: &Rules, v: &View, active: &Set) -> BTreeMap<Id, Id> {
    seeds_with(w, rules, v, active, &Set::new())
}

/// `seeds`, those of the writes in `pressed` (trusted writes a walk failed) also taking every
/// self-removal of their grant they do not name (`Rules::leave_by_list`).
fn seeds_with(w: &World, rules: &Rules, v: &View, active: &Set, pressed: &Set) -> BTreeMap<Id, Id> {
    let mut d = BTreeMap::new();
    for &r in active {
        let (Some(h), Kind::Grant { role, until, may_grant, .. }) = (w.sets(r), &w.commits[r].kind) else { continue };
        let after = alive((*role, *until), w.commits[r].ts);
        let exempt = if rules.exempt_chain { chain(w, &v.held, r) } else { Set::new() };
        for &j in &v.held {
            // its value as `j` needs it (`Until::Plain`: as at its own `ts`)
            let a = if rules.until == Until::Plain { after } else { alive((*role, *until), w.commits[j].ts) };
            let n = || need(w, rules, j, h, true);
            // (`leave_by_list`: a self-removal of its grant only where it fails, every one it does
            // not name, as the walk would judging it; the walk judges it where it applies)
            let leave = rules.leave_by_list && w.leave(j) && w.sets(j) == Some(h) && !rest_of(w, rules, j).contains(&h);
            let unmet = || if leave { pressed.contains(&r) } else { !rules.seeds_by_need || !n().met(a, grantable(a, *may_grant)) };
            let unfallen = rules.close == Close::Unfallen && w.closes(j).is_some();
            if w.grant_class(j) && w.key(j) < w.key(r) && w.cid(j) != w.cid(r) && rests_on(w, rules, j, h) && !exempt.contains(&j) && !unfallen && !w.in_frontier(r, j) && unmet() {
                d.entry(j).or_insert(r);
            }
        }
        let cands: Vec<Id> = v.held.iter().copied().filter(|&j| w.grant_class(j) && w.key(j) < w.key(r)).collect();
        let mine: Set = d.iter().filter(|(_, x)| **x == r).map(|(j, _)| *j).collect();
        for j in widen(w, rules, r, &cands, &mine) {
            d.entry(j).or_insert(r);
        }
    }
    d
}

/// The settled walk under the active trusted writes, and the seeds with their trusted writes.
fn settle(w: &World, rules: &Rules, v: &View, active: &Set, pressed: &Set) -> (Walk, BTreeMap<Id, Id>) {
    let d0 = seeds_with(w, rules, v, active, pressed);
    let wk = walk(w, rules, v, &d0.keys().copied().collect());
    (wk, d0)
}

fn role_at(w: &World, p: &Pass, e: Grant, pos: Key) -> Role {
    role_at_ts(w, p, e, pos, pos.0)
}

/// Whether a delta along `hops` positioned at `pos`, stamped `ts`, stands for role `r` against the
/// cuts of its path (`cuts`: on its hops, below `r`), `answers` saying which cut its list or an
/// addendum answers (spec/validity.md §2.1 Content; `Answers`).
#[allow(clippy::too_many_arguments)]
fn stands(w: &World, rules: &Rules, p: &Pass, hops: &[Grant], pos: Key, ts: u32, r: Role, cuts: &[&Low], answers: &dyn Fn(&Low) -> bool) -> bool {
    let after = |l: &&&Low| w.key(l.id) > pos;
    if rules.answers == Answers::AnyCut {
        return (hops.iter().all(|&e| role_at(w, p, e, pos) >= r) && !cuts.iter().any(|l| after(&l))) || cuts.iter().any(|l| answers(l));
    }
    hops.iter().all(|&e| {
        let on = cuts.iter().filter(|l| l.grant == e);
        // under `PerGrant` a cut answered by a later cut of its grant that took down a re-grant
        // (the grant gave `r` untimed just before it) is answered
        let regrant = |l: &Low| {
            let k = w.key(l.id);
            let last = p.hist.get(&e).and_then(|h| h.iter().rev().find(|(x, _)| *x < k));
            last.is_some_and(|&(x, (role, until))| role >= r && until.is_none() && !p.shut(e, w.commits[l.id].ts, Some(x)))
        };
        let latest = on.clone().filter(|l| answers(l) && regrant(l)).map(|l| w.key(l.id)).max();
        let answers = |l: &Low| answers(l) || rules.answers == Answers::PerGrant && latest.is_some_and(|k| w.key(l.id) < k);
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

/// The first point of a path along `grants` for role `r` (spec/validity.md §2.5 Re-grant): the
/// latest over its grants of the key of the first write the settled walk applies giving it `r` or
/// above, its `until` disregarded; a record grant's is the start (KEY0).
fn first_applied(p: &Pass, grants: &[Grant], r: Role) -> Option<Key> {
    let first = |e: &Grant| {
        if p.records.contains(e) {
            return Some((0, 0, 0));
        }
        p.hist.get(e)?.iter().find(|(_, v)| v.0 >= r).map(|x| x.0)
    };
    grants.iter().map(first).collect::<Option<Vec<Key>>>().map(|k| k.into_iter().max().unwrap_or((0, 0, 0)))
}

/// Whether a delta along `hops` at `pos` is valid by re-grant for `r`: every grant gives `r` in the
/// final state and the delta is ordered after the path's first point.
fn regranted(p: &Pass, hops: &[Grant], pos: Key, r: Role) -> bool {
    let fin = finals(p);
    hops.iter().all(|e| fin.get(e).is_some_and(|x| *x >= r)) && first_applied(p, hops, r).is_some_and(|k| k == (0, 0, 0) || pos > k)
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

/// Valid content-class commits, and the addenda among them that vouch. Addenda are judged first
/// as content no addendum vouches for (spec/validity.md §2.3: an addendum vouches for plain content
/// alone), then every commit with the addenda found valid.
fn content(w: &World, rules: &Rules, v: &View, p: &Pass) -> (Set, Set) {
    let first = judged(w, rules, v, p, &Set::new());
    let gives = |a: Id| rest_of(w, rules, a).iter().all(|&e| role_at(w, p, e, w.pos(a)) >= Role::Write);
    let vouching: Set = first.iter().copied().filter(|&a| matches!(w.commits[a].kind, Kind::Addendum { .. }) && gives(a)).collect();
    (judged(w, rules, v, p, &vouching), vouching)
}

/// The valid content-class commits where the addenda in `vouching` (valid, their path giving
/// write) vouch.
fn judged(w: &World, rules: &Rules, v: &View, p: &Pass, vouching: &Set) -> Set {
    let mut valid = Set::new();
    // a fixpoint only under `cover_facts`, where a carried write is judged where a valid cover states it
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
            let r = Role::Write;
            // an own cover stands while an explicit lowering by its writer naming it applies,
            // whatever it takes from its grant where this node holds it, its path having given the
            // role just before it (spec/validity.md §2.6 Own cover)
            let lowering = |l: Id| w.lowers(l).is_some() && !w.leave(l) && !p.by_flag.contains(&l);
            if rules.own_cover
                && w.commits[i].own
                && hops.iter().all(|&e| role_at(w, p, e, pos) >= r)
                && p.applied.iter().any(|&l| lowering(l) && w.commits[l].author == w.commits[i].author && w.key(l) >= pos && w.in_frontier(l, i))
            {
                next.insert(i);
                continue;
            }
            let cuts: Vec<&Low> = p.lows.iter().filter(|l| l.explicit && hops.contains(&l.grant) && l.before >= r && l.after < r).collect();
            // a cut is answered by its own list, or by a vouching addendum against it, for plain
            // content alone (spec/validity.md §2.3)
            let plain = matches!(w.commits[i].kind, Kind::Content);
            let answers = |l: &Low| {
                w.in_frontier(l.id, i)
                    || (plain
                        && vouching.iter().any(|&a| match &w.commits[a].kind {
                            Kind::Addendum { removal, list } => {
                                w.commits[a].on == w.commits[i].on
                                    && list.iter().any(|&c| w.names(c, i))
                                    && !(rules.no_own_addendum && w.commits[a].author == w.commits[i].author)
                                    && w.cid(l.id) == w.cid(*removal)
                                    && w.key(l.id) > pos
                                    && w.key(l.id) < w.pos(a)
                            }
                            _ => false,
                        }))
            };
            if stands(w, rules, p, &hops, pos, w.commits[i].ts, r, &cuts, &answers) || regranted(p, &hops, pos, r) {
                next.insert(i);
            }
        }
        if next == valid {
            return valid;
        }
        valid = next;
    }
}

/// The content a valid purge request holds a right over (spec/history.md §2). Under
/// `purge_classes` each named delta is judged alone, by the members of its purge-by set the request
/// holds (`holds`); else by the `author` class alone (a request by author P, valid, holds the right
/// over the earlier deltas on its thing whose purge author is exactly P, P on its chain). Under
/// `purge_copies` the writes a valid cover shows of a commit not held (`copied`) are named too.
fn purges(w: &World, rules: &Rules, v: &View, rights: &BTreeMap<Id, Right>, valid: &Set, copied: &Set) -> Set {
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
        let right = rights.get(&q).copied().unwrap_or_default();
        out.extend(cands.iter().copied().filter(|&d| named(d) && right.over(w, rules, q, d)));
    }
    out
}

/// The roles a content-class part holds as a purge request (spec/history.md §2 Holding a
/// role), each judged at its key along its path (`holds`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Right {
    pub admin: bool,
    pub write: bool,
}

impl Right {
    /// Whether part `q`, holding these roles, holds a right over delta `d` (spec/history.md §2
    /// Who may purge): `admin` over any; `write` over one purgeable by `writer`, or by
    /// `author_or_admin` where `q`'s chain holds `d`'s purge author.
    fn over(self, w: &World, rules: &Rules, q: Id, d: Id) -> bool {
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
/// admin), where the walk applies it as a closing part (spec/history.md §11 Destruction).
fn right_of(w: &World, rules: &Rules, p: &Pass, valid: &Set, q: Id) -> Right {
    if w.closes(q).is_some() {
        return Right { admin: p.applied.contains(&q), write: false };
    }
    Right { admin: holds(w, rules, p, valid, q, Role::Admin), write: holds(w, rules, p, valid, q, Role::Write) }
}

/// Whether request `q` holds role `r` on its thing (spec/history.md §2: exactly when a
/// delta of it needing `r`, along its path, at its key would be valid, spec/validity.md §2.1): it stands
/// against each cut of its path below `r` (`stands`), a cut answered by its list or by a valid
/// addendum by a holder of `r` against it (`purge_addenda`), or the path is re-granted for `r`.
/// Under `purge_at_key` the first clause's role alone.
fn holds(w: &World, rules: &Rules, p: &Pass, valid: &Set, q: Id, r: Role) -> bool {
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
        w.in_frontier(l.id, q)
            || (rules.purge_addenda
                && valid.iter().any(|&a| match &w.commits[a].kind {
                    Kind::Addendum { removal, list } => {
                        w.commits[a].on == on
                            && list.iter().any(|&c| w.names(c, q))
                            && !(rules.no_own_addendum && w.commits[a].author == w.commits[q].author)
                            && w.cid(l.id) == w.cid(*removal)
                            && w.key(l.id) > pos
                            && w.key(l.id) < w.pos(a)
                            && gives(a)
                    }
                    _ => false,
                }))
    };
    stands(w, rules, p, &hops, pos, w.commits[q].ts, r, &cuts, &answers) || regranted(p, &hops, pos, r)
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
/// its trust set.
pub fn judge(w: &World, rules: &Rules, v: &View) -> Reading {
    let ours = |k: &Kept| std::ptr::eq(k.0, w);
    if let Some(rd) = KEPT.with(|k| k.borrow().as_ref().filter(|k| ours(k)).and_then(|k| k.1.get(rules)?.get(v).cloned())) {
        return rd;
    }
    let rd = judge_afresh(w, rules, v);
    KEPT.with(|k| {
        if let Some(k) = k.borrow_mut().as_mut().filter(|k| ours(k)) {
            k.1.entry(*rules).or_default().insert(v.clone(), rd.clone());
        }
    });
    rd
}


fn judge_afresh(w: &World, rules: &Rules, v: &View) -> Reading {
    let mut active: Set = v.trust.iter().copied().filter(|i| v.held.contains(i) && w.sets(*i).is_some()).collect();
    let mut void = Set::new();
    // the trusted writes a walk failed: their seeds take every self-removal of their grant they
    // do not name (`Rules::leave_by_list`)
    let mut pressed = Set::new();
    // what some pass of any walk the reading reads applied: an earlier round's or a void
    // check's walk decides which trusted writes are void, so what it applied gives
    let mut ever = Set::new();
    let (mut rounds, mut passes, mut walked, mut checked) = (0, 0, 0, 0);
    loop {
        let (mut wk, d0) = settle(w, rules, v, &active, &pressed);
        rounds += wk.rounds;
        passes += wk.passes;
        walked += wk.walked;
        checked += wk.checked;
        ever.append(&mut wk.ever);
        let applied: Set = wk.pass.applied.iter().copied().collect();
        let failing: Vec<Id> = active.iter().copied().filter(|r| !applied.contains(r)).collect();
        // a failing write first takes every self-removal of its grant it does not name
        let press: Vec<Id> = failing.iter().copied().filter(|r| rules.leave_by_list && !pressed.contains(r)).collect();
        if !press.is_empty() {
            rounds += 1;
            pressed.extend(press);
            continue;
        }
        // void: each failing write the walk does not apply without the other failing writes'
        // seeds either, or every failing one where none is (spec/validity.md §5.1 Seeds)
        let mut gone: Vec<Id> = failing.clone();
        if rules.void_alone && failing.len() > 1 {
            gone.retain(|&r| {
                let rest: Set = active.iter().copied().filter(|j| *j == r || !failing.contains(j)).collect();
                let mut t = settle(w, rules, v, &rest, &pressed).0;
                ever.append(&mut t.ever);
                !t.pass.applied.contains(&r)
            });
            if gone.is_empty() {
                gone = failing;
            }
        }
        if !gone.is_empty() {
            rounds += 1;
            // which writes fail is read again under the writes left
            pressed.clear();
            for r in gone {
                active.remove(&r);
                void.insert(r);
            }
            continue;
        }
        let (valid, vouching) = content(w, rules, v, &wk.pass);
        let copied = if !rules.cover_facts {
            valid.iter().filter_map(|&c| match &w.commits[c].kind { Kind::Cover { carries } => Some(carries.iter().copied().filter(|j| !valid.contains(j))), _ => None }).flatten().collect()
        } else {
            Set::new()
        };
        let rights: BTreeMap<Id, Right> = v.held.iter().filter(|&&q| matches!(w.commits[q].kind, Kind::Purge { .. })).map(|&q| (q, right_of(w, rules, &wk.pass, &valid, q))).collect();
        let purged = purges(w, rules, v, &rights, &valid, &copied);
        let mut dropper = wk.dropper;
        dropper.extend(d0);
        let (keys, fin): (BTreeMap<Grant, Role>, BTreeMap<Grant, Role>) = finals(&wk.pass).into_iter().partition(|(e, _)| is_key(e.0));
        let mut rd = Reading {
            keys: keys.into_iter().filter(|(_, r)| *r > Role::None).collect(),
            lowered: wk.pass.lows.iter().map(|l| l.id).collect(),
            by_flag: wk.pass.by_flag.clone(),
            valid,
            purged,
            rights,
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
            voided: wk.voided,
            ever,
            stray: Set::new(),
            rounds,
            passes,
            walked,
            checked,
        };
        rd.stray = unjustified(w, rules, v, &rd);
        return rd;
    }
}

/// The dropped commits whose drop the reading does not justify (`Reading::stray`): read from
/// the reading's applied set, trust set and lists alone.
fn unjustified(w: &World, rules: &Rules, v: &View, rd: &Reading) -> Set {
    rd.dropped
        .iter()
        .copied()
        .filter(|&j| {
            let Some(&r) = rd.dropper.get(&j) else { return true };
            let seed = v.trust.contains(&r) && !rd.void.contains(&r);
            let Some(h) = w.sets(r) else { return true };
            let lowering = seed || (rules.lowering(w, r).is_some() && !w.leave(r));
            !(rd.applied.contains(&r) && lowering && w.key(j) < w.key(r) && rests_on(w, rules, j, h) && !w.in_frontier(r, j))
        })
        .collect()
}

/// Forks: the candidates (`Candidates`: held grant writes of another holder's grant giving it
/// below admin at their `ts`, but finalizes; under `Candidates::Explicit` no self-removal and none
/// applied as a may-grant grant where trusted), not trusted and not dropped by a trusted write's
/// seeds, whose trust changes the reading (what applies, what is valid, the roles), or (`joint`)
/// a reach-back candidate whose trust beside the others changes it from the others alone.
/// spec/validity.md §5.3 Open forks asks instead that the walk not apply it, that it apply once trusted and
/// lower its grant (finding 21); a removal that applies but whose reach-back the walk cannot undo
/// (its drops of a lowering that dropped in turn, or of a grant a lowering applied under) changes
/// the reading once trusted and is shown only by this rule (finding 16). A grant at admin is never
/// one: trusted, its seeds drop its holder's earlier writes, so an honest re-grant would be shown.
/// What a node forgetting every held commit that gives nothing reads otherwise than one
/// keeping all (spec/validity.md §4 What gives): a commit gives nothing where each part
/// of it is grant-class, untrusted, no fork (another side's contested write, §5.2) and applied
/// by no pass (`Reading::ever`; `settled_only`, the weaker control: by no settled walk,
/// `Reading::applied`). A fork applying in no pass of the reading can still be what voided a
/// trusted write, so forgetting it would move the reading. Compared: what users observe, which
/// held writes the settled walk applies and which some pass applies, so a node forgetting
/// judges what it keeps as one keeping all does.
pub fn forget_moves(w: &World, rules: &Rules, v: &View, settled_only: bool) -> Option<String> {
    let rd = judge(w, rules, v);
    let mut gives = if settled_only { rd.applied.clone() } else { rd.ever.clone() };
    gives.extend(forks(w, rules, v));
    let cids: BTreeSet<Id> = v.held.iter().map(|&i| w.cid(i)).collect();
    let gone: Vec<Id> = cids.into_iter().filter(|&c| w.part_ids(c).filter(|j| v.held.contains(j)).all(|j| w.grant_class(j) && !gives.contains(&j) && !v.trust.contains(&j))).flat_map(|c| w.part_ids(c)).collect();
    if gone.is_empty() {
        return None;
    }
    let lv = v.clone().without(&gone);
    let lr = judge(w, rules, &lv);
    let kept = |s: &Set| -> Set { s.iter().copied().filter(|j| lv.held.contains(j)).collect() };
    if lr.observed(w) != rd.observed(w) {
        return Some(format!("forgetting {gone:?} moves what is observed"));
    }
    if kept(&lr.applied) != kept(&rd.applied) || kept(&lr.ever) != kept(&rd.ever) {
        return Some(format!("forgetting {gone:?} moves which writes apply: settled {:?} -> {:?}, some pass {:?} -> {:?}", rd.applied, lr.applied, rd.ever, lr.ever));
    }
    None
}

pub fn forks(w: &World, rules: &Rules, v: &View) -> Vec<Id> {
    forks_by(w, rules, v, |t, rd| t.applied != rd.applied || t.valid != rd.valid || t.roles != rd.roles || t.keys != rd.keys)
}

/// `forks`, with what a candidate's trust must change given: `differs(trusting it, the
/// reading)` (osis-perm's walk judges grant-class parts first: what applies and the roles).
pub fn forks_by(w: &World, rules: &Rules, v: &View, differs: impl Fn(&Reading, &Reading) -> bool) -> Vec<Id> {
    let rd = judge(w, rules, v);
    let explicit = rules.candidates == Candidates::Explicit;
    let cands: Vec<Id> = v
        .held
        .iter()
        .copied()
        .filter(|&r| {
            let Kind::Grant { holder, .. } = &w.commits[r].kind else { return false };
            *holder != w.commits[r].author
                && rules.lowering(w, r).is_some()
                && !(explicit && w.leave(r))
                && !v.trust.contains(&r)
                && !rd.dropper.get(&r).is_some_and(|d| v.trust.contains(d))
                // trusted, a write with no seeds of its own reads as untrusted: the same walk (one
                // the walk does not apply fails trusted: its seeds take its grant's unnamed leaves)
                && !seeds_with(w, rules, v, &Set::from([r]), &if rd.applied.contains(&r) { Set::new() } else { Set::from([r]) }).is_empty()
        })
        .collect();
    // the reach-back candidates: those whose drops include another candidate-shaped lowering;
    // tried together, each left out in turn (one alone is the plain test)
    let back: Set = if rules.joint { cands.iter().copied().filter(|&r| rd.dropper.iter().any(|(&j, &d)| d == r && candidate(w, rules, j))).collect() } else { Set::new() };
    let trusting = |s: &Set| View { trust: v.trust.union(s).copied().collect(), ..v.clone() };
    let joint = (back.len() > 1).then(|| judge(w, rules, &trusting(&back)));
    let mut out = vec![];
    for r in cands {
        let t = judge(w, rules, &v.clone().trusting_also(r));
        if explicit && t.by_flag.contains(&r) {
            continue;
        }
        let jointly = || {
            joint.as_ref().is_some_and(|all| back.contains(&r) && !all.by_flag.contains(&r) && differs(all, &judge(w, rules, &trusting(&back.iter().copied().filter(|&x| x != r).collect()))))
        };
        if differs(&t, &rd) || jointly() {
            out.push(r);
        }
    }
    out
}


/// The role grant `e` gives just before commit `i` in `rd`, read from its history.
fn gave(w: &World, rd: &Reading, e: Grant, i: Id) -> Role {
    let rec = if w.is_record(e) { (Role::Admin, None) } else { (Role::None, None) };
    let last = rd.hist.get(&e).and_then(|h| h.iter().rev().find(|(k, _)| *k < w.key(i)));
    if shut(&rd.closed, rd.close, e, w.commits[i].ts, last.map(|x| x.0)) {
        return Role::None;
    }
    alive(last.map_or(rec, |x| x.1), w.commits[i].ts)
}

/// Seed `j` of `r` is signed with authority in `rd` (spec/validity.md §5.4): its least need at
/// `r`'s hop that hop met just before it (what the hop lets grant: its role where the value
/// applied last before it carries the flag).
fn signed_seed(w: &World, rules: &Rules, rd: &Reading, r: Id, j: Id) -> bool {
    w.sets(r).is_some_and(|h| {
        let at = gave(w, rd, h, j);
        let last = rd.hist.get(&h).and_then(|v| v.iter().rev().find(|(k, _)| *k < w.key(j)));
        let flag = last.is_some_and(|(k, _)| matches!(w.commits[k.2].kind, Kind::Grant { may_grant: true, .. }));
        need(w, rules, j, h, flag_grant(w, j).is_some()).met(at, grantable(at, flag))
    })
}

/// Lowering `l`'s path gave admin just before it in `rd` (spec/validity.md §5.4 Signed with
/// authority).
fn with_authority(w: &World, rd: &Reading, l: Id) -> bool {
    w.rests(l).iter().all(|&e| gave(w, rd, e, l) >= Role::Admin)
}

/// Exclusion follows the reading (spec/validity.md §5: keys and content come from what the
/// reading defeats), against view `v`: `alike`, a trusted lowering whose trust changes nothing of
/// the reading (`Reading::observed`'s roles and content, and which grant writes apply) changes
/// nothing defeated; `dropped`, each lowering seed (no self-removal) signed with authority that the
/// trust set drops (the reading with its lowering untrusted, with every trusted lowering taking it
/// untrusted, or with nothing trusted applies it; the node's does not) is defeated. Each failure described.
pub fn defeat_failures(w: &World, rules: &Rules, v: &View) -> (Option<String>, Option<String>) {
    let (mut alike, mut dropped) = (None, None);
    if v.trust.is_empty() {
        return (None, None);
    }
    let rd = judge(w, rules, v);
    let (_, d) = fork_lowerings(w, rules, v);
    let seeds_of = seeds_once(w, rules, v);
    let bare = judge(w, rules, &View { held: v.held.clone(), trust: Set::new() });
    for &r in &v.trust {
        let less = View { held: v.held.clone(), trust: v.trust.iter().copied().filter(|&x| x != r).collect() };
        let without = judge(w, rules, &less);
        let same = without.applied == rd.applied && without.valid == rd.valid && without.roles == rd.roles && without.keys == rd.keys;
        if same && alike.is_none() {
            let (_, d2) = fork_lowerings(w, rules, &less);
            if d2 != d {
                alike = Some(format!("trusting {r} changes nothing read, yet defeats {d:?}, without it {d2:?}"));
            }
        }
        // applying where `r` is untrusted beside the rest, where every trusted lowering taking it
        // is, or where nothing is trusted: so two sides taking one seed, or each enough alone,
        // are not each judged against the other still trusted
        let applies = |j: Id| {
            let takers = View { held: v.held.clone(), trust: v.trust.iter().copied().filter(|&x| !seeds_of(x).contains(&j)).collect() };
            without.applied.contains(&j) || bare.applied.contains(&j) || judge(w, rules, &takers).applied.contains(&j)
        };
        let lost: Vec<Id> = seeds_of(r).into_iter().filter(|&j| rules.lowering(w, j).is_some() && !w.leave(j) && signed_seed(w, rules, &rd, r, j) && !rd.applied.contains(&j) && !d.contains(&j) && applies(j)).collect();
        if !lost.is_empty() && dropped.is_none() {
            dropped = Some(format!("trusting {r} drops lowerings {lost:?}, signed with authority, undefeated"));
        }
    }
    (alike, dropped)
}

/// The fork lowerings of view `v` and, of them, the defeated (spec/validity.md §5.4): each fork
/// (each trusted lowering counting the seeds `Rules::exclusion` gives it, where there is one, and
/// each open fork with its seeds signed with authority), each such seed that is a lowering, and
/// every held lowering signed with authority that cannot stand beside a fork; defeated, those the
/// node's reading does not apply. Read from the reading, never fed back into it.
pub fn fork_lowerings(w: &World, rules: &Rules, v: &View) -> (Set, Set) {
    let rd = judge(w, rules, v);
    let seeds_of = seeds_once(w, rules, v);
    let signed_seed = |r: Id, j: Id| signed_seed(w, rules, &rd, r, j);
    let authority = |l: Id| with_authority(w, &rd, l);
    // a lowering (spec/validity.md §1.1): no self-removal
    let lowering = |j: Id| rules.lowering(w, j).is_some() && !w.leave(j);
    let signed = |r: Id| -> Set { seeds_of(r).into_iter().filter(|&j| signed_seed(r, j)).collect() };
    let mut found: BTreeMap<Id, Set> = forks(w, rules, v).into_iter().map(|r| (r, signed(r))).collect();
    // the forks the trust set decides
    let trusted: Vec<Id> = v.trust.iter().copied().filter(|r| v.held.contains(r) && candidate(w, rules, *r)).collect();
    if rules.exclusion == Exclusion::DecidesBare && !trusted.is_empty() {
        let bare = View { held: v.held.clone(), trust: Set::new() };
        for f in forks(w, rules, &bare).into_iter().filter(|&f| trusted.iter().any(|&r| f == r || against_by(w, rules, r, f, &seeds_of))) {
            let s = signed(f);
            found.entry(f).or_insert(s);
        }
    }
    // the forks the trusted lowerings deciding the reading decide together: the open forks of
    // the walk trusting none of them that are one or that one cannot stand beside
    if rules.exclusion == Exclusion::Decides {
        let dset = deciding(w, rules, v, &trusted.iter().copied().collect());
        let rest = View { held: v.held.clone(), trust: v.trust.iter().copied().filter(|x| !dset.contains(x)).collect() };
        for f in forks(w, rules, &rest).into_iter().filter(|&f| dset.iter().any(|&r| f == r || against_by(w, rules, r, f, &seeds_of))) {
            let s = signed(f);
            found.entry(f).or_insert(s);
        }
    }
    // and those each trusted lowering decides beside the rest
    if matches!(rules.exclusion, Exclusion::Decides | Exclusion::DecidesRest) {
        for &r in &trusted {
            let rest = View { held: v.held.clone(), trust: v.trust.iter().copied().filter(|&x| x != r).collect() };
            for f in forks(w, rules, &rest).into_iter().filter(|&f| f == r || against_by(w, rules, r, f, &seeds_of)) {
                let s = signed(f);
                found.entry(f).or_insert(s);
            }
        }
    }
    for &r in trusted.iter().filter(|_| matches!(rules.exclusion, Exclusion::AllSeeds | Exclusion::Dropped)) {
        let s = signed(r);
        let s: Set = if rules.exclusion == Exclusion::Dropped && !s.is_empty() {
            let without = judge(w, rules, &View { held: v.held.clone(), trust: v.trust.iter().copied().filter(|&x| x != r).collect() });
            s.into_iter().filter(|j| without.applied.contains(j) && !rd.applied.contains(j)).collect()
        } else {
            s
        };
        if !s.is_empty() {
            found.entry(r).or_insert(s);
        }
    }
    let mut out = Set::new();
    for (r, s) in found {
        out.insert(r);
        out.extend(s.into_iter().filter(|&j| lowering(j)));
        let beside = |l: Id| (w.key(l) < w.key(r) && rules.lowering(w, l).is_some_and(|h| w.rests(r).contains(&h))) || seeds_of(l).contains(&r);
        out.extend(v.held.iter().copied().filter(|&l| l != r && lowering(l) && authority(l) && beside(l)));
    }
    let defeated = out.iter().copied().filter(|j| !rd.applied.contains(j)).collect();
    (out, defeated)
}

/// A fork candidate: an explicit lowering of another holder's grant (no self-removal).
fn candidate(w: &World, rules: &Rules, r: Id) -> bool {
    rules.lowering(w, r).is_some() && !w.leave(r) && w.sets(r).is_some_and(|h| h.0 != w.commits[r].author)
}

/// Lowering `l` cannot stand beside lowering `r` (notes/write-path.md §1 F4): `r`'s
/// seeds take it, its seeds take `r`, or it is ordered before `r` and lowers a hop of `r`'s own
/// path (where it applies `r` holds no role).
pub fn against(w: &World, rules: &Rules, v: &View, r: Id, l: Id) -> bool {
    against_by(w, rules, r, l, &seeds_once(w, rules, v))
}

/// Each lowering's own seeds over `v` (the writes `seeds` gives it trusted alone), each worked
/// out once however often it is asked (`against_by` over many pairs).
pub fn seeds_once<'a>(w: &'a World, rules: &'a Rules, v: &'a View) -> impl Fn(Id) -> Set + 'a {
    let memo: RefCell<BTreeMap<Id, Set>> = RefCell::default();
    move |x| memo.borrow_mut().entry(x).or_insert_with(|| seeds(w, rules, v, &Set::from([x])).into_keys().collect()).clone()
}

/// `against`, each lowering's seeds read from `seeds_of` (a caller judging many pairs over one
/// view computes each once).
pub fn against_by(w: &World, rules: &Rules, r: Id, l: Id, seeds_of: &dyn Fn(Id) -> Set) -> bool {
    let earlier = rules.sides != Sides::ChoiceSeeds && w.key(l) < w.key(r) && rules.lowering(w, l).is_some_and(|h| w.rests(r).contains(&h));
    l != r && (earlier || seeds_of(r).contains(&l) || seeds_of(l).contains(&r))
}

/// A choice of lowering `r` (F4): `r` is trusted, and no lowering that cannot stand beside it
/// (`against`) stays trusted.
pub fn choose(w: &World, rules: &Rules, v: &View, r: Id) -> View {
    let mut out = v.clone();
    if rules.sides != Sides::ChoiceAdds {
        let seeds_of = seeds_once(w, rules, v);
        out.trust.retain(|&l| !against_by(w, rules, r, l, &seeds_of));
    }
    out.trust.insert(r);
    out
}

/// The counter-removals of a node's recorded sides (F5): the held explicit lowerings a trusted
/// lowering's seeds take whose choice (`choose`) would change the reading. Shown beside the open
/// forks (`forks`) while both are held.
pub fn countered(w: &World, rules: &Rules, v: &View) -> Vec<Id> {
    let active: Set = v.trust.iter().copied().filter(|i| v.held.contains(i)).collect();
    let cands: Vec<Id> = seeds(w, rules, v, &active).into_keys().filter(|&j| candidate(w, rules, j) && !v.trust.contains(&j)).collect();
    if rules.sides == Sides::Untold {
        return vec![];
    }
    if cands.is_empty() || rules.sides == Sides::ToldAll {
        return cands;
    }
    let rd = judge(w, rules, v);
    cands
        .into_iter()
        .filter(|&j| {
            let t = judge(w, rules, &choose(w, rules, v, j));
            t.applied != rd.applied || t.valid != rd.valid || t.roles != rd.roles || t.keys != rd.keys
        })
        .collect()
}

/// The members of `among` (trusted lowerings) that decide view `v`'s reading together (spec/
/// validity.md §5.2 Sides decide together): while trusting none of the undecided changes the
/// reading, each undecided one whose trust alone beside the rest changes it decides, or, where
/// none does, every one of them. Never one judged against the others still trusted: two sides
/// taking one seed, or each enough alone, hide each other there.
pub fn deciding(w: &World, rules: &Rules, v: &View, among: &Set) -> Set {
    let same = |a: &Reading, b: &Reading| a.applied == b.applied && a.valid == b.valid && a.roles == b.roles && a.keys == b.keys;
    let rd = judge(w, rules, v);
    let mut left: Set = among.iter().copied().filter(|x| v.trust.contains(x)).collect();
    if rules.sides == Sides::Rest {
        return left.into_iter().filter(|&u| !same(&judge(w, rules, &View { held: v.held.clone(), trust: v.trust.iter().copied().filter(|&x| x != u).collect() }), &rd)).collect();
    }
    let mut out = Set::new();
    while !left.is_empty() {
        let base = View { held: v.held.clone(), trust: v.trust.iter().copied().filter(|x| !left.contains(x)).collect() };
        let bare = judge(w, rules, &base);
        if same(&bare, &rd) {
            break;
        }
        let mut found: Set = left
            .iter()
            .copied()
            .filter(|&u| {
                let mut t = base.clone();
                t.trust.insert(u);
                !same(&judge(w, rules, &t), &bare)
            })
            .collect();
        if found.is_empty() {
            if rules.sides == Sides::Alone {
                break;
            }
            found = left.clone();
        }
        left.retain(|x| !found.contains(x));
        out.extend(found);
    }
    out
}

/// View `v` once its node takes the walk's side in every side told (`deciding`), again while
/// that makes another decide.
pub fn walk_side(w: &World, rules: &Rules, v: &View) -> View {
    let mut out = v.clone();
    loop {
        let told = deciding(w, rules, &out, &out.trust);
        if told.is_empty() {
            return out;
        }
        out.trust.retain(|x| !told.contains(x));
    }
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

/// The evidence closure of `unit` over `avail` (spec/validity.md §3 Evidence of a commit): the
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

// ---- The keys layer: A's epochs under a standing fork (spec/keys.md §9 Established and current) ----

/// What one node's reading gives the keys layer: A's admins and the departures it knows.
#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    pub node: Thing,
    pub admins: Things,
    pub departures: Set,
}

impl Side {
    pub fn of(w: &World, rd: &Reading, node: Thing, a: Thing) -> Side {
        Side {
            node,
            admins: rd.roles.iter().filter(|(e, r)| e.1 == a && **r == Role::Admin).map(|(e, _)| e.0).collect(),
            departures: rd.lowered.iter().copied().filter(|&i| w.commits[i].on == a).collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Withdraw {
    /// spec/keys.md §9 Established and current as written: a valid rotation is current whatever it covers; the
    /// knowing re-key answers a current epoch not covering a known departure; a node withdraws
    /// an epoch not current whose rotator may not rotate.
    AsWritten,
    /// The fix: an epoch covering a departure the node's walk does not apply is the other
    /// side's: it is read, never current, supersedes nothing and is not answered.
    SideOnly,
}

#[derive(Clone, Debug)]
pub struct Epoch {
    pub rotator: Thing,
    pub covers: Set,
    pub boxes: Things,
    pub supersedes: BTreeSet<usize>,
}

/// Every node holds every epoch; each pass, each node in turn rotates A when the rule says so.
/// Returns the epochs (0 the first, valid everywhere) and the rotations made per pass.
pub fn rotations(passes: usize, rule: Withdraw, sides: impl Fn(usize) -> Vec<Side>) -> (Vec<Epoch>, Vec<usize>) {
    let mut eps = vec![Epoch { rotator: 0, covers: Set::new(), boxes: Things::new(), supersedes: BTreeSet::new() }];
    let mut per = vec![];
    for pass in 0..passes {
        let mut made = 0;
        for s in sides(pass) {
            let cur = current(&eps, &s, rule);
            let counted = |i: usize| counts(&eps, i, &s, rule);
            let superseded = |i: usize| (0..eps.len()).any(|f| counted(f) && eps[f].supersedes.contains(&i));
            let withdrawn: Vec<usize> = (1..eps.len()).filter(|&i| !counted(i) && !superseded(i) && (eps[i].rotator == s.node || !s.admins.contains(&eps[i].rotator))).collect();
            if !s.admins.contains(&s.node) || (!cur.is_empty() && cur.iter().all(|&i| eps[i].covers.is_superset(&s.departures)) && withdrawn.is_empty()) {
                continue;
            }
            let supersedes = cur.into_iter().chain(withdrawn).collect();
            eps.push(Epoch { rotator: s.node, covers: s.departures.clone(), boxes: s.admins.clone(), supersedes });
            made += 1;
        }
        per.push(made);
    }
    (eps, per)
}

fn counts(eps: &[Epoch], i: usize, s: &Side, rule: Withdraw) -> bool {
    i == 0 || (s.admins.contains(&eps[i].rotator) && (rule == Withdraw::AsWritten || eps[i].covers.is_subset(&s.departures)))
}

/// The epochs current at a node: counting, superseded by no counting epoch.
pub fn current(eps: &[Epoch], s: &Side, rule: Withdraw) -> Vec<usize> {
    (0..eps.len()).filter(|&i| counts(eps, i, s, rule) && !(0..eps.len()).any(|f| counts(eps, f, s, rule) && eps[f].supersedes.contains(&i))).collect()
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
