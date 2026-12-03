//! What a node keeping a thing unread holds of it (spec/sync.md §3 Kept unread): its sync secrets,
//! and nothing else (no roster, chain, `keys.0` or commit).

use crate::engine::Core;
use osis_base::{Role, Tid};
use osis_crypto::{Epoch, Secret32};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What this node keeps of thing `t` unread (spec/sync.md §3 Held sync secrets): the sync secrets
/// it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unread {
    /// The secrets held that a step of the thing's `sync.0` state bears.
    pub secrets: BTreeMap<Epoch, Secret32>,
    /// Every sync secret held of the thing (`secrets` and those no such step bears yet): what is
    /// judged against the steps registered with this node (its stored path, osis-sync's;
    /// spec/crypto.md §4 Established: a step of its stored path bearing the secret's sync key).
    pub candidates: BTreeMap<Epoch, Secret32>,
}

impl Unread {
    pub(crate) fn holds_any(&self) -> bool {
        !self.secrets.is_empty()
    }
}

/// The sync key of sync secret `s` (spec/sync-store.md §2).
pub(crate) fn sync_key(s: &Secret32) -> [u8; 32] {
    osis_crypto::role_key(osis_crypto::RoleKey::Sync, s).verifying_key().to_bytes()
}

impl Core {
    /// `t` as this node keeps it unread (`Unread`; `memo`: every unit judgement of it asks).
    pub(crate) fn unread(&self, t: &Tid) -> Arc<Unread> {
        self.unread_of.get(t, || Arc::new(self.unread_derived(t)))
    }

    fn unread_derived(&self, t: &Tid) -> Unread {
        // what role commits gave (a box applied, a lowering) and claims gave (a sync holder's,
        // spec/sync-store.md §3 Taking a claim): `t`'s own sync secrets, never derived ones
        let candidates: BTreeMap<Epoch, Secret32> = self.ix.secrets.get(t).map(|e| e.role(Role::Sync).held().map(|(e, s)| (e, s.secret().clone())).collect()).unwrap_or_default();
        // borne by a step of its `sync.0`, or of the path heard of its unit, its tid
        let recorded = self.ix.steps.get(t);
        let heard: Vec<[u8; 32]> = self.heard.get(t).into_iter().flat_map(|p| p.iter().map(|st| st.keys.sync.to_bytes()).collect::<Vec<_>>()).collect();
        let bears = |k: &[u8; 32]| recorded.as_ref().is_some_and(|r| r.bears_sync(k)) || heard.contains(k);
        let secrets = candidates.iter().filter(|(_, s)| bears(&sync_key(s))).map(|(e, s)| (*e, s.clone())).collect();
        Unread { secrets, candidates }
    }
}
