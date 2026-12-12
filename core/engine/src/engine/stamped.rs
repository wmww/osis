//! The node's stamped state (`State`, notes/snapshot-reads-design.md, The engine's state): every
//! fact a verdict reads, each in a stamped container (or a memo over them), so what a verdict
//! read is all its inputs. `Core` holds it beside what only the writer touches (work lists,
//! scratch, events, sessions); a verdict takes a `State` (through `engine::judge::Judge`), so a
//! read of a writer's field does not compile.

use super::{Indexes, held, maps::JMap};
use osis_base::{Ak, CommitId, Tid};
use crate::identity::Identity;
use osis_base::memo;
use std::sync::Arc;

/// The stamped state (the module doc).
#[derive(Clone)]
pub struct State {
    /// The indexes: a failed transaction puts them back.
    pub ix: Indexes,
    pub id: Identity,
    /// The paged maps' key index hash key, derived from the node's seed (`engine::pages`): fixed
    /// for the node, so a reader opening a paged state reads it as the writer laid it out.
    pub key_salt: [u8; 32],
    pub(crate) timelines: held::Timelines,
    /// The sides taken in forks (`crate::sides`), the walk's trust set; `detect`:
    /// fork detection is on (after open: a held set loaded again has no arrivals).
    pub sides: crate::sides::Sides,
    /// The local schema of each app AK, registered or written with here (`records::SCHEMAS`):
    /// typed views for undo and large-value write-back, also after a restart (snapshots need
    /// none). Never from the wire. Indexed: a failed transaction's registration goes with its
    /// record.
    pub schemas: JMap<String, Arc<osis_schema::Schema>>,
    /// The step's time (`memo::Clock`, wall ms): the wall clock as each step began (a
    /// transaction, node-sync's step), the one time every rule reads (`Core::now`); a memo reads
    /// it whole or up to the next time that moves its answer (`until`).
    pub time: memo::Clock,
    /// What a waiting snapshot part carries, per (commit, part index), as a held snapshot's
    /// bound (`retention::snapshot::Carried`; `None`: no snapshot it can join): decoded once while
    /// its commit waits (`retention::pending`, `memo`).
    pub(crate) waiting_carried: memo::Memo<(CommitId, usize), Option<crate::retention::snapshot::Carried>>,
    /// `Core::epochs` per thing (`memo`).
    pub(crate) epochs_of: memo::Memo<Tid, Option<Arc<osis_keys::ThingEpochs>>>,
    /// `State::taken_roots` per thing (`memo`).
    pub(crate) taken_roots_of: memo::Memo<Tid, Arc<std::collections::BTreeSet<(Tid, osis_crypto::Epoch)>>>,
    /// `State::keyset_view` per thing (`memo`).
    pub(crate) keyset_views: memo::Memo<Tid, Arc<osis_keys::ThingEpochs>>,
    /// The holders of each thing sealed below their role for keys, with the cap
    /// (`rotation::members::seal_caps`, `memo`).
    pub(crate) seal_caps: memo::Memo<Tid, Arc<std::collections::BTreeMap<Tid, Option<osis_base::Role>>>>,
    /// Link keys whose seed this node holds for now: they sign commits (`Mutation::sign_as`) and
    /// open their boxes by their seed's secrets. Derived: each is held exactly while
    /// `held_link_keys` or a followed link names it (`Engine::settle_link_key`). In memory only.
    pub link_keys: memo::Stamped<Tid, Arc<Identity>>,
    /// `retention::history::of` per aspect: its setting timeline (`memo`).
    pub(crate) setting_timelines: memo::Memo<(Tid, Ak), crate::retention::history::Kept>,
    /// `refs::kept::holds_history` per thing (`memo::Cutoff`): a commit's kept references verdict
    /// reads its row, so a setting change leaving it as it was moves none of them.
    pub(crate) kept_on: memo::Cutoff<Tid, bool>,
    /// Wanted things a peer found, with the chains it named (spec/sync-opens.md §4 Wanted).
    /// `Engine::set_found` sets it.
    pub(crate) found: crate::sync::Found,
    /// The forks held (`State::forks_held`, `memo`).
    pub(crate) forks: memo::Memo<(), Arc<Vec<crate::sides::Fork>>>,
    /// Per thing, the forks whose forked thing's reach holds it (`State::forks_reaching`).
    pub(crate) forks_of: memo::Memo<Tid, Arc<Vec<crate::sides::Fork>>>,
    /// Per list of forks, a walk per side of them (`State::side_walks`).
    pub(crate) side_walks: memo::Memo<Arc<Vec<crate::sides::Fork>>, Arc<Vec<crate::sides::SideWalk>>>,
    /// Per thing, the best role a side gives this node there (`State::side_role`).
    pub(crate) side_roles: memo::Memo<Tid, Option<osis_base::Role>>,
    /// The things this node holds pending (`State::fork_pending`).
    pub(crate) fork_pending: memo::Memo<(), Arc<std::collections::BTreeSet<Tid>>>,
    /// `retention::snapshot::covered` per (cover, body, aspect) (`memo`): a verdict reads it.
    pub(crate) covers: memo::Memo<(CommitId, CommitId, Tid, Ak), Option<bool>>,
    /// Links this node redeems (`Engine::follow_link`): K to the link key L, held in
    /// `link_keys`. K's unit, its tid, is in the sync set while followed
    /// (spec/sync-set.md §2). In memory only: sync holds the link durably and follows it again
    /// at a start.
    pub(crate) followed_links: crate::per_unit::heads::FollowedLinks,
    /// The trees of each thing's sources, counted as their roots moved (`tree_refs`), read by
    /// (thing, blob): stamped, so a verdict reads them.
    pub(crate) reach: super::tree_refs::Reaches,
    /// How each thing syncs (`State::thing_sync`, the one copy of it, `memo::Cutoff`, refreshed
    /// first by `Engine::follow_thing_rows`).
    pub(crate) thing_syncs: memo::Cutoff<Tid, crate::sync::ThingSync>,
    /// The things whose kept unit this node holds while it reads them, as sync's records found
    /// it (spec/sync-set.md §2 Kept units at readers). `Engine::set_kept_at_readers` sets it.
    pub(crate) kept_at_readers: memo::StampedSet<Tid>,
    /// The sync passes in flight and how many ended (`retention::needed::Flights`): when a thing
    /// outside the node closure is judged. Set between transactions (`Engine::passes_in_flight`).
    pub(crate) flights: crate::retention::needed::Flights,
    /// Records from record blobs nothing awaits yet (`apply::waits::Loose`).
    pub(crate) loose: crate::apply::Loose,
}

impl State {
    /// A committed view's copy (notes/snapshot-reads-design.md, The engine's state): the facts as
    /// they stand (persistent maps: a pointer copy a field), the memos, cutoffs and clock shared
    /// with this state's, so a read at the view takes and keeps derived values by the view rule.
    pub(crate) fn view_copy(&self) -> State {
        let State { ix, id, key_salt, timelines, sides, schemas, time, waiting_carried, epochs_of, taken_roots_of, keyset_views, seal_caps, link_keys, setting_timelines, kept_on, found, forks, forks_of, side_walks, side_roles, fork_pending, covers, followed_links, reach, thing_syncs, kept_at_readers, flights, loose } = self;
        State {
            ix: ix.clone(),
            id: id.clone(),
            key_salt: *key_salt,
            timelines: timelines.clone(),
            sides: sides.clone(),
            schemas: schemas.clone(),
            time: time.share(),
            waiting_carried: waiting_carried.share(),
            epochs_of: epochs_of.share(),
            taken_roots_of: taken_roots_of.share(),
            keyset_views: keyset_views.share(),
            seal_caps: seal_caps.share(),
            link_keys: link_keys.clone(),
            setting_timelines: setting_timelines.share(),
            kept_on: kept_on.share(),
            found: found.clone(),
            forks: forks.share(),
            forks_of: forks_of.share(),
            side_walks: side_walks.share(),
            side_roles: side_roles.share(),
            fork_pending: fork_pending.share(),
            covers: covers.share(),
            followed_links: followed_links.clone(),
            reach: reach.clone(),
            thing_syncs: thing_syncs.share(),
            kept_at_readers: kept_at_readers.clone(),
            flights: flights.clone(),
            loose: loose.clone(),
        }
    }

    /// Every cutoff's keys due now, for a view published now (`memo::Cutoff::freeze`).
    pub(crate) fn freeze(&self, due: &mut memo::Due) {
        self.kept_on.freeze(due);
        self.thing_syncs.freeze(due);
    }
}

impl std::ops::Deref for super::Core {
    type Target = State;
    fn deref(&self) -> &State {
        &self.st
    }
}

impl std::ops::DerefMut for super::Core {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.st
    }
}
