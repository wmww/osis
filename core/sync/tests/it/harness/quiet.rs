//! The must-hold checks at quiet (`World::run`): each node logs its must-hold bodies, and every caught-up reader
//! holds what another holds so. Whole each time: rule worlds are small.

use super::World;
use osis_blob::Unit;
use osis_engine::sync::{BodyId, Holding};
use osis_sync::ConnId;
use std::collections::BTreeMap;

impl World {
    /// Both checks, on the nodes online.
    pub(super) fn must_holds(&mut self) {
        let on: Vec<usize> = (0..self.len()).filter(|i| self.online(*i)).collect();
        let mut musts: BTreeMap<usize, BTreeMap<Unit, Vec<BodyId>>> = BTreeMap::new();
        let mut stuck = Vec::new();
        for &i in &on {
            let dials = self.engine(i).publishes_dial().unwrap();
            for (s, id) in self.node(i).node.read().must_bodies() {
                musts.entry(i).or_default().entry(s).or_default().push(id);
                let pulled = dials || self.node(i).node.status_of(&s).is_some_and(|x| !x.sources.is_empty());
                let missing = self.engine(i).body_facts(&s, &id).unwrap().missing;
                if pulled && !missing && !self.holds_body(i, &s, &id) {
                    stuck.push((i, s, id));
                }
            }
        }
        assert!(stuck.is_empty(), "must-hold bodies with no entry at quiet (node, S, body): {stuck:?}");
        if !self.liars.is_empty() {
            return;
        }
        let mut lost = Vec::new();
        for &j in &on {
            let peers: BTreeMap<ConnId, usize> = self.links_of(j).into_iter().collect();
            for (s, h) in self.store(j).syncs() {
                if !matches!(h, Holding::Read | Holding::Log) {
                    continue;
                }
                let Some(st) = self.node(j).node.status_of(&s) else { continue };
                let holders: Vec<usize> = st.sources.iter().filter(|(_, x)| x.caught_up).filter_map(|(c, _)| peers.get(c).copied()).filter(|i| on.contains(i)).collect();
                for i in holders {
                    for id in musts.get(&i).and_then(|m| m.get(&s)).cloned().unwrap_or_default() {
                        // what it opens no entry of is not its to read; one fetched may wait to open
                        let blobs = self.engine(i).commit_blobs(&id.commit).unwrap();
                        let planted = self.engine(j).core.faults.open_fault.clone();
                        let opens = blobs.iter().filter(|b| !planted.contains(b)).any(|b| self.engine(i).blob_body(&s, b) == Some(id) && self.store(i).entry(&s, b).unwrap().is_some_and(|e| e.role() || self.engine(j).entry_order(&s, b, &e.wrap).is_some()));
                        let held = self.engine(j).holds_commit(&id.commit) || self.engine(j).pends(&id.commit);
                        if opens && !held {
                            lost.push((i, j, s, id));
                        }
                    }
                }
            }
        }
        assert!(lost.is_empty(), "must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, body): {lost:?}");
    }

    /// Whether node `i`'s store has an entry of body `id` under `s`.
    fn holds_body(&mut self, i: usize, s: &Unit, id: &BodyId) -> bool {
        let blobs = self.engine(i).commit_blobs(&id.commit).unwrap();
        blobs.iter().any(|b| self.store(i).entry(s, b).unwrap().is_some() && self.engine(i).blob_body(s, b) == Some(*id))
    }
}
