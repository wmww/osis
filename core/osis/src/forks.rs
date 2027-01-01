//! Forks, which every node settles for itself: people cut each other off, or an actor's keys were replaced apart, none
//! having seen the other's (spec/validity.md §5, spec/actors.md §3.3).

use crate::commit_id::CommitId;
use crate::error::{Error, Result};
use crate::handle::{Osis, Reads};
use osis_base::{ActorId, Role, Tid};

/// What one party of a fork did (`Taking::took`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Took {
    /// It revoked or lowered this actor on `Taking::thing`.
    Role(ActorId),
    /// It gave `Taking::author`, an actor, new keys: somebody behind that actor shut somebody out, and another did so apart.
    Keys,
}

/// One party of a fork: in `commit`, `author` took something. A fork is several, each taking away the ground
/// another stands on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taking {
    /// The commit that made it. With `took`, it names the taking (`Osis::choose_side`).
    pub commit: CommitId,
    /// The thing it is on; none for an actor's keys.
    pub thing: Option<Tid>,
    /// Who made it.
    pub author: ActorId,
    /// What it did.
    pub took: Took,
    /// Whether it counts at this node. Where none of a fork's over roles does, the thing is pending here.
    pub stands: bool,
    /// Who would have a grant on `thing` were it chosen, and its role.
    pub roles: Vec<(ActorId, Role)>,
}

/// Takings `forks` lists at most (a revoked admin can sign any number); the rest are counted. A resource bound: at 0
/// none are listed and all counted, at infinity a hostile flood of k revokes lists k per call.
const LIST_MAX: usize = 64;

impl Reads {
    /// The forks on what this node reads, each the revokes that make it, and how many revokes were left out: a
    /// hostile flood of them could make the list as long as the flood.
    /// `Unsupported` on a client with an actor of its own.
    pub fn forks(&self) -> Result<(Vec<Vec<Taking>>, usize)> {
        if !self.has_store() {
            return self.forward(crate::port::method::FORKS, ());
        }
        self.read_answer(|| "forks".into(), crate::watch::digest, |r| {
            let (forks, left) = r.v.forks(LIST_MAX);
            let taking = |t: osis_engine::Taking| Taking { commit: CommitId(t.commit), thing: t.thing, author: t.author, took: t.actor.map_or(Took::Keys, Took::Role), stands: t.stands, roles: t.roles.into_iter().collect() };
            Ok((forks.into_iter().map(|f| f.into_iter().map(taking).collect()).collect(), left))
        })
    }
}

impl Osis {
    /// Makes one party of a fork count at this node, whatever the others say, until another is chosen: other nodes
    /// may stand on another side until they switch, and read something else then. Switching may re-read everything the
    /// fork touches and is slow on a long history.
    ///
    /// Choosing the revoke of the role by which this node made a revoke of its own in the fork **gives way for everybody**: its
    /// own falls at every node, whichever side they stood on, and between two nobody is asked any more. You are out: what you
    /// did by that role since falls too, and only a new grant lets you in again. Where that would not make it fall, as where each
    /// of three revoked both others, the choice is this node's alone, as any, and `forks` lists the fork still. `Invalid` when no fork held has that party; `Unsupported` on a
    /// client with an actor of its own.
    pub fn choose_side(&self, commit: CommitId, took: Took) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::CHOOSE_SIDE, (commit, took));
        }
        let actor = match took {
            Took::Role(a) => Some(a),
            Took::Keys => None,
        };
        self.locked(|l| match l.engine().choose(commit.0, actor) {
            Err(osis_engine::Error::UnknownCommit(_)) => Err(Error::Invalid("no fork here has that party".into())),
            r => Ok(r?),
        })
    }
}
