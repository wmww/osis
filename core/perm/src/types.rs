//! Abstract grant-write records the node hands perm (spec/validity.md §1; core types of
//! spec/data-model.md §9). The node adapts commit headers and deltas into these; perm parses no
//! bytes. Every record is untrusted: perm never panics on one.

use osis_base::{CommitId, Actor, Role, KeyActorId, Tid, Ts, Time};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Position in the joint order (spec/validity.md §1.2): (`ts`, author node, commit
/// ID): the write's key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Point {
    pub ts: Ts,
    pub node: Tid,
    pub commit: CommitId,
}

/// A `roles.0` grant value (spec/data-model.md §9 `grant`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Grant {
    pub role: Role,
    /// The grant counts as removed from `wall_ms(t) >= until` (spec/permissions.md §2.2).
    pub until: Option<Time>,
    /// The may-grant flag (spec/permissions.md §2.2): its actor may add new actors up to its role.
    pub may_grant: bool,
    /// With `until`: its passing says retain (spec/keys.md §13 Retain).
    pub retain: bool,
    /// Granted without history: the read n the actor reads from (spec/keys.md §8);
    /// `None` is 0.
    pub floor: Option<u64>,
}

impl Grant {
    pub fn new(role: Role) -> Grant {
        Grant { role, until: None, may_grant: false, retain: false, floor: None }
    }
    /// The value a removal saying retain writes (spec/keys.md §13 Retain): `until` 0, gone at every
    /// clock.
    pub fn kept_end() -> Grant {
        Grant { until: Some(osis_base::Time(0)), ..Grant::new(osis_base::Role::Read) }
    }
    /// Whether this value lets what it gives be granted (spec/validity.md §1.1): it gives
    /// admin or carries the may-grant flag.
    pub fn lets_grant(&self) -> bool {
        self.role == osis_base::Role::Admin || self.may_grant
    }
    /// Whether this value is a removal's saying retain.
    pub fn says_retain(&self) -> bool {
        self.until == Some(osis_base::Time(0))
    }
    /// Whether this value, once it has no alive value after it, ended saying retain: a removal's
    /// saying so, or one whose `until` passed written to retain (spec/keys.md §13 Retain).
    pub fn ends_retaining(&self) -> bool {
        self.says_retain() || self.until.is_some() && self.retain
    }
    /// Alive at `ts`; `None` is the end of time, where every grant with an `until` is gone.
    pub fn alive_at(&self, ts: Option<Ts>) -> bool {
        match (self.until, ts) {
            (None, _) => true,
            (Some(u), Some(ts)) => ts.wall_ms() < u,
            (Some(_), None) => false,
        }
    }
}

/// `new` removes `old` or lowers it in every component (role, may-grant flag, `until`; a floor at least
/// the old one: a lower floor hands history): the shape of a self-removal (spec/permissions.md §2.3).
pub fn lowers(new: Option<&Grant>, old: Option<&Grant>) -> bool {
    match (new, old) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(n), Some(o)) => {
            let until_le = match (n.until, o.until) {
                (_, None) => true,
                (None, Some(_)) => false,
                (Some(a), Some(b)) => a <= b,
            };
            n.role <= o.role && n.may_grant <= o.may_grant && until_le && n.floor.unwrap_or(0) >= o.floor.unwrap_or(0)
        }
    }
}

/// Whether `new` gives, or lets grant, less than `old`, every `until` disregarded but a removal's.
pub(crate) fn takes_down(new: Option<&Grant>, old: Option<&Grant>) -> bool {
    let role = |g: Option<&Grant>| g.filter(|g| !g.says_retain()).map(|g| g.role);
    let lets = |g: Option<&Grant>| role(g.filter(|g| g.lets_grant()));
    role(new) < role(old) || lets(new) < lets(old)
}

/// What a lowerer had received (spec/validity.md §1.7; spec/data-model.md §9 `frontier`):
/// commit IDs of the commits resting on the lowered hop that the lowerer received,
/// ascending and distinct (shared with the header that carried them: 32 B an ID).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Frontier(Arc<[CommitId]>);

impl Frontier {
    /// The frontier of `ids`, in any order.
    pub fn new(ids: impl IntoIterator<Item = CommitId>) -> Frontier {
        let ids: BTreeSet<CommitId> = ids.into_iter().collect();
        Frontier(ids.into_iter().collect())
    }

    /// The frontier of `ids`, ascending and distinct already (a header's).
    pub fn of_sorted(ids: Arc<[CommitId]>) -> Frontier {
        debug_assert!(ids.is_sorted_by(|a, b| a < b), "frontier IDs ascending and distinct");
        Frontier(ids)
    }

    /// Its commit IDs, ascending.
    pub fn commits(&self) -> &[CommitId] {
        &self.0
    }

    /// Its commit IDs, shared (what a header carries).
    pub fn ids(&self) -> Arc<[CommitId]> {
        self.0.clone()
    }

    /// Whether the frontier covers the writes of `commit`: it lists the commit's ID.
    pub fn covers(&self, commit: &CommitId) -> bool {
        self.0.binary_search(commit).is_ok()
    }
}

/// One `roles.0` grant write of a role commit: the grant of `actor` on `target`, `None`
/// for a removal.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct GrantOp {
    pub target: Tid,
    /// A thing or a key.
    pub actor: Actor,
    pub grant: Option<Grant>,
    pub end: End,
}

/// What a commit's header says of a grant write's actor (spec/commits.md §2).
///
/// Invariant: whom a commit ends is read from its signed header alone, so whoever holds a part back, its
/// author among them, leaves nobody unable to tell whom it ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    /// Not named: the write never takes the grant down.
    No,
    Named,
    /// Named, and the part saying what a lowering leaves is not held: read as leaving nothing.
    Withheld,
    /// Named, its part not held, by a header that marks no grant: it leaves nothing, whatever the part says.
    Gone,
}

/// The grant writes of a role commit (spec/commits.md §2).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RoleCommit {
    pub id: CommitId,
    pub ts: Ts,
    /// Its author (header field 1): the thing it is signed as, and the key that signed it.
    pub author: Tid,
    pub key: KeyActorId,
    /// The things its one stated path lists and the hops it marks direct (spec/wire.md §4
    /// `Path`).
    pub listed: Vec<Tid>,
    pub direct: osis_base::format::PathMarks,
    /// Its frontier (an explicit lowering's list, spec/validity.md §1.7), resolved from its
    /// link if large.
    pub frontier: Option<Arc<Frontier>>,
    pub ops: Vec<GrantOp>,
}

impl RoleCommit {
    pub fn point(&self) -> Point {
        Point { ts: self.ts, node: self.author, commit: self.id }
    }

    /// The things between its author and `t` along which it writes `t` (spec/permissions.md §1.4
    /// Path): the listed things, less the last where that is `t`.
    pub fn path_to(&self, t: &Tid) -> &[Tid] {
        match self.listed.split_last() {
            Some((last, rest)) if last == t => rest,
            _ => &self.listed,
        }
    }
}

/// A part's identity: part `.1` of commit `.0`, in its actor's numbering (`paths::Commit`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct WriteId(pub CommitId, pub u32);

/// The earlier of two optional expiries.
pub(crate) fn earliest(a: Option<Time>, b: Option<Time>) -> Option<Time> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// Puts `k` in `s` or takes it out (`on`); whether it was in.
pub(crate) fn mark<K: Ord + Clone>(s: &mut osis_base::flat::Set<K>, k: K, on: bool) -> bool {
    if on { s.insert(k).is_some() } else { s.remove(&k).is_some() }
}
