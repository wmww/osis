//! Forks, which every node settles for itself: people cut each other off, none having seen the other's removal
//! (spec/validity.md §5).

use crate::commit_id::CommitId;
use crate::error::{Error, Result};
use crate::handle::Osis;
use osis_base::{Actor, Role, Tid};

/// One removal of a fork: in `commit`, `author` removed or lowered `actor` on `thing`, or made `thing` no
/// actor any more or destroyed it (`actor` is `None`). A fork is several, each taking away the ground another stands on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taking {
    /// The commit that made it. With `actor`, it names the taking (`Osis::choose_side`).
    pub commit: CommitId,
    /// The thing it is on.
    pub thing: Tid,
    /// Who made it.
    pub author: Tid,
    /// Whom it removed or lowered.
    pub actor: Option<Actor>,
    /// Whether it counts at this node. Where none of a fork's does, the thing is pending here.
    pub stands: bool,
    /// Who would have a grant on `thing` were it chosen, and its role.
    pub roles: Vec<(Actor, Role)>,
}

/// Takings `forks` lists at most (a removed admin can sign any number); the rest are counted. A resource bound: at 0
/// none are listed and all counted, at infinity a hostile flood of k removals lists k per call.
const LIST_MAX: usize = 64;

impl Osis {
    /// The forks on what this node reads, each the removals that make it, and how many removals were left out: a
    /// hostile flood of them could make the list as long as the flood.
    /// `Unsupported` on a client with a thing of its own.
    pub fn forks(&self) -> Result<(Vec<Vec<Taking>>, usize)> {
        if !self.has_store() {
            return self.forward(crate::port::method::FORKS, ());
        }
        self.locked(|l| {
            let (forks, left) = l.engine().forks(LIST_MAX);
            let taking = |t: osis_engine::Taking| Taking { commit: CommitId(t.commit), thing: t.thing, author: t.author, actor: t.actor, stands: t.stands, roles: t.roles.into_iter().collect() };
            Ok((forks.into_iter().map(|f| f.into_iter().map(taking).collect()).collect(), left))
        })
    }

    /// Makes one removal of a fork count at this node, whatever the others say, until another is chosen: other nodes
    /// may stand on another side until they switch, and read something else then. Switching may re-read everything the
    /// fork touches and is slow on a long history.
    ///
    /// Choosing the removal of the role by which this node made a removal of its own in the fork **gives way for everybody**: its
    /// own falls at every node, whichever side they stood on, and between two nobody is asked any more. You are out: what you
    /// did by that role since falls too, and only a new grant lets you in again. Where that would not make it fall, as where each
    /// of three removed both others, the choice is this node's alone, as any, and `forks` lists the fork still. `Invalid` when no fork held has that removal; `Unsupported` on a
    /// client with a thing of its own.
    pub fn choose_side(&self, commit: CommitId, actor: Option<Actor>) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::CHOOSE_SIDE, (commit, actor));
        }
        self.locked(|l| match l.engine().choose(commit.0, actor) {
            Err(osis_engine::Error::UnknownCommit(_)) => Err(Error::Invalid("no fork here has that removal".into())),
            r => Ok(r?),
        })
    }
}
