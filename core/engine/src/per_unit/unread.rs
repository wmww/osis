//! What a node keeping a thing in a blind store holds of it (spec/sync.md §3 Kept in a blind store): its sync secrets,
//! and nothing else (no roster, chain, `keys.0` or commit).

use crate::engine::Core;
use osis_base::{Role, Tid};
use osis_crypto::{Epoch, Secret32};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What this node keeps of thing `t` in a blind store (spec/sync.md §3 Held sync secrets): the sync secrets
/// it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unread {
    /// Every sync secret of the thing's own held here (osis-sync's `unread` judges them against
    /// the head).
    pub secrets: BTreeMap<Epoch, Secret32>,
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
    /// `t` as this node keeps it in a blind store (`Unread`; `memo`: every unit judgement of it asks).
    pub(crate) fn unread(&self, t: &Tid) -> Arc<Unread> {
        self.units.unread_of.get(t, || Arc::new(self.unread_derived(t)))
    }

    fn unread_derived(&self, t: &Tid) -> Unread {
        // what role commits gave (a box applied, a lowering) and claims gave (a sync holder's,
        // spec/sync-store.md §3 Taking a claim): `t`'s own sync secrets, never derived ones
        let secrets = self.ix.secrets.get(t).map(|e| e.role(Role::Sync).held().map(|(e, s)| (e, s.secret().clone())).collect()).unwrap_or_default();
        Unread { secrets }
    }
}
