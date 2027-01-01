//! What the node hands perm (`Commit`), and names of its parts. The node adapts commit headers and deltas into these;
//! perm parses no bytes and never panics on one.

use osis_base::{ActorId, ActingKeyId, Ak, CommitId, Role, Tid, Ts};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A `roles.0` grant value (spec/data-model.md §9 `grant`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Grant {
    pub role: Role,
    /// The may-grant flag (spec/permissions.md §2.2): whoever has write behind its actor, or that one itself, may add new actors
    /// up to its role.
    pub may_grant: bool,
    /// Granted without history: the read n the actor reads from (spec/keys.md §8);
    /// `None` is 0.
    pub floor: Option<u64>,
}

impl Grant {
    pub fn new(role: Role) -> Grant {
        Grant { role, may_grant: false, floor: None }
    }
    /// Whether whoever has it may add actors in some way: it gives admin or carries the may-grant flag.
    pub fn lets_grant(&self) -> bool {
        self.role == osis_base::Role::Admin || self.may_grant
    }
}

/// The level (spec/actors.md §4) at which what needs role `r` is to be signed: a key for read signs no commit.
pub(crate) fn signed_at(r: Role) -> Role {
    r.max(Role::Write)
}

/// `new` revokes `old` or lowers it in every component (role, may-grant flag; a floor at least
/// the old one: a lower floor hands history): the shape of a self-revoke (spec/permissions.md §2.3).
pub fn lowers(new: Option<&Grant>, old: Option<&Grant>) -> bool {
    match (new, old) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(n), Some(o)) => {
            n.role <= o.role && n.may_grant <= o.may_grant && n.floor.unwrap_or(0) >= o.floor.unwrap_or(0)
        }
    }
}

/// What a lowerer had received (spec/validity.md §1.7; spec/data-model.md §9 `list`):
/// commit IDs of the commits resting on the lowered grant that the lowerer received,
/// ascending and distinct (shared with the header that carried them: 32 B an ID).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct CommitList(Arc<[CommitId]>);

impl CommitList {
    /// The list of `ids`, in any order.
    pub fn new(ids: impl IntoIterator<Item = CommitId>) -> CommitList {
        let ids: BTreeSet<CommitId> = ids.into_iter().collect();
        CommitList(ids.into_iter().collect())
    }

    /// The list of `ids`, ascending and distinct already (a header's).
    pub fn of_sorted(ids: Arc<[CommitId]>) -> CommitList {
        debug_assert!(ids.is_sorted_by(|a, b| a < b), "list IDs ascending and distinct");
        CommitList(ids)
    }

    /// Its commit IDs, ascending.
    pub fn commits(&self) -> &[CommitId] {
        &self.0
    }

    /// Its commit IDs, shared (what a header carries).
    pub fn ids(&self) -> Arc<[CommitId]> {
        self.0.clone()
    }

    /// Whether the list covers the writes of `commit`: it lists the commit's ID.
    pub fn covers(&self, commit: &CommitId) -> bool {
        self.0.binary_search(commit).is_ok()
    }
}

/// A part's identity: part `.1` of commit `.0`, by its place in `Commit::parts`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct WriteId(pub CommitId, pub u32);

/// Puts `k` in `s` or takes it out (`on`); whether it was in.
pub(crate) fn mark<K: Ord + Clone>(s: &mut osis_base::flat::Set<K>, k: K, on: bool) -> bool {
    if on { s.insert(k).is_some() } else { s.remove(&k).is_some() }
}

/// A held commit.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub id: CommitId,
    pub ts: Ts,
    /// The wall ms this node received it at (spec/actors.md §4.2).
    pub received: u64,
    pub author: ActorId,
    /// The keys of its author that signed it.
    pub signed: Vec<ActingKeyId>,
    /// What a role commit says for others, but for a list against its own lowerings (`GrantWrite::list`).
    pub word: Option<Word>,
    /// In the header's order: a part's index here is its `WriteId` index.
    pub parts: Vec<Part>,
}

/// The words of a role commit on `on` (spec/actors.md §5): it speaks for each commit of `names` against each of `against`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub on: Tid,
    pub names: CommitList,
    /// Commits of lowerings on `on`, and successions.
    pub against: Vec<CommitId>,
}

/// One part: what it writes on `on`.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub on: Tid,
    pub kind: PartKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PartKind {
    Grant(GrantWrite),
    /// Any other delta, judged as content (spec/validity.md §2).
    Delta(Delta),
    /// A part nothing is read of, keeping its place among the commit's parts.
    None,
}

/// A write on `actor`'s grant: a `roles.0` write.
#[derive(Clone, Debug, PartialEq)]
pub struct GrantWrite {
    pub actor: ActorId,
    /// `None`: a revoke.
    pub value: Option<Grant>,
    /// Its list (spec/validity.md §1.7).
    pub list: Option<CommitList>,
}

/// A delta judged as content (spec/validity.md §2).
#[derive(Clone, Debug, PartialEq)]
pub struct Delta {
    pub aspect: Ak,
    /// The role its aspect needs: write, admin for an admin-only aspect, read where it only adds seals (spec/keys.md §1).
    pub needs: Role,
    pub class: DeltaClass,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeltaClass {
    /// A content commit's delta.
    Plain,
    /// A role part judged like content (`secrets.0`, `keys.0`).
    RolePart,
    /// A snapshot's delta, carrying copies of these commits' writes on its thing and aspect (spec/validity.md §2.4).
    /// `own`: marked as its author's own cover.
    Snapshot { carries: CommitList, own: bool },
    /// A purge request on this part's thing (spec/history.md §8 Purge). `destroy`: a request on `created.0`.
    Purge { destroy: bool },
}

/// The roles a purge request holds (spec/history.md §2 Holding a role): admin, and write, each judged as a delta of it
/// needing that role. A destruction holds admin alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RequestRoles {
    pub admin: bool,
    pub write: bool,
}

/// A delta's verdict (spec/validity.md §2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Content {
    Valid,
    /// Not valid, but shown by a valid snapshot's copy (spec/validity.md §2.4 Copies).
    Copied,
    /// Not known to be its author's (spec/actors.md §4.3): it counts for nothing, and may yet come to.
    Hidden,
    Invalid,
}
