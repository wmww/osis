//! Judgement for units in a blind store (spec/sync-judgement.md §6, spec/sync-set.md §3).
//!
//! Principle: a node keeping S in a blind store holds the sync secrets of S's thing that its boxes give and
//! those it held when it stopped reading (spec/sync.md §3), and S's head as the engine judges it
//! from S's role parts (the store's served head). It keeps S while a head sync key is one a
//! held secret derives; at a head whose sync keys none derives it drops its copy and keeps
//! nothing (`Store::set_unheld`), showing the secrets it holds (of no head epoch), and testing its
//! claim keys at its head, so a source holding a grant or re-seal there opens S and shows the
//! entry carrying its claim, which it takes (spec/sync-judgement.md §6 Stops).
//! Leaving is `leave`'s: S is kept here while it waits there. Model: the NetKeep TLA model (removed; git history).
//!
//! Work follows change: the units this node syncs kept in a blind store (`set::SyncsFollow`, O(moved)),
//! and each S's judgement through one `Effects` key that reads its secrets and head by key, so a
//! head move or a box judges only its own S.
//!
//! State: `kept` (per S: stranded, credentials), which `opens` and `status` read stamped.
//! Nothing durable of its own: a start settles every key once.

use crate::types::FromEngine;
use crate::types::{Cx, Result};
use crate::types::Unit;
use osis_base::memo::{Effects, Stamped};
use osis_crypto::kdf::sync_proof;
use osis_crypto::{RoleKey, Secret32, SigningSecret, role_key, role_key_seed};
use osis_engine::sync::Holding;
use osis_blob::{Head, HeadId};
use std::collections::BTreeSet;
use std::sync::Arc;

/// What a node keeping S in a blind store opens and acts with, from its held sync secrets and its store's head
/// (spec/sync-opens.md §4 Admissible: the sync proof of a head sync key).
#[derive(Clone, Debug)]
pub struct UnreadCredentials {
    /// Its head (spec/sync-opens.md §4 Admissible) when a held secret derives a head sync key,
    /// else none.
    pub step: Option<HeadId>,
    /// The sync key and sync proof (spec/sync-store.md §2) of each sync secret it shows, newest
    /// first: every one held, those of head sync epochs first.
    pub keys: Vec<(SigningSecret, Secret32)>,
    /// The head's sync keys (empty: no head).
    pub head: Vec<[u8; 32]>,
    /// At a head past its keys, its claim keys there (`Engine::unread_claim_keys`), tested, each
    /// with its claimant keyset's X25519 key (none: the public's).
    pub claims: Vec<(Option<[u8; 32]>, SigningSecret)>,
}

impl PartialEq for UnreadCredentials {
    fn eq(&self, o: &UnreadCredentials) -> bool {
        self.step == o.step
            && self.keys.len() == o.keys.len()
            && self.keys.iter().zip(&o.keys).all(|((a, p), (b, q))| p == q && a.verifying_key() == b.verifying_key())
            && self.head == o.head
            && self.claims.len() == o.claims.len()
            && self.claims.iter().zip(&o.claims).all(|((h, a), (g, b))| h == g && a.verifying_key() == b.verifying_key())
    }
}

/// One S kept in a blind store as of the last settle.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// Its head names no sync key a held secret derives (spec/sync-judgement.md §6; stranded,
    /// spec/sync-status.md §4 Stranded): it keeps no entry of S, and tests those bound to its head for its
    /// claims.
    pub stranded: bool,
    /// `None` when it shows no sync proof.
    pub credentials: Option<Arc<UnreadCredentials>>,
}

/// What one S is judged on, every value read by key (spec/sync-judgement.md §6).
pub struct Judged<'a> {
    /// The sync secrets of S's thing held here, by epoch.
    pub secrets: &'a [(osis_crypto::Epoch, Secret32)],
    /// S's head as its store serves it.
    pub head: Option<&'a Head>,
    /// Its claim keys at its head (`Engine::unread_claim_keys`), where no held secret derives a
    /// head sync key.
    pub claims: &'a [(Option<[u8; 32]>, SigningSecret)],
}

/// spec/sync-judgement.md §6 (keeps, stops), over plain values.
pub fn judge(j: &Judged) -> Kept {
    osis_base::costs::count("unread: judged", 1);
    // each sync secret held, newest first (distinct), with its sync key and proof
    let mut secrets: Vec<(&osis_crypto::Epoch, &Secret32)> = j.secrets.iter().map(|(e, x)| (e, x)).collect();
    secrets.sort_by(|a, b| b.0.cmp(a.0));
    let mut seen = BTreeSet::new();
    secrets.retain(|(_, x)| seen.insert(*x.expose()));
    let held: Vec<(SigningSecret, Secret32)> = secrets.into_iter().map(|(_, x)| (role_key(RoleKey::Sync, x), Secret32::from_bytes(sync_proof(&role_key_seed(RoleKey::Sync, x))))).collect();
    let keep = |stranded: bool, credentials: Option<UnreadCredentials>| Kept { stranded, credentials: credentials.map(Arc::new) };
    let Some(head) = j.head else {
        // no head yet: every sync secret it holds is shown, so a reader's test finds S here and a
        // box at a self-made epoch hides no genuine one (spec/sync-opens.md §4 Admissible)
        return keep(false, (!held.is_empty()).then(|| UnreadCredentials { step: None, keys: held, head: Vec::new(), claims: Vec::new() }));
    };
    let head_keys: Vec<[u8; 32]> = head.keys(RoleKey::Sync).iter().map(|k| k.to_bytes()).collect();
    let at_head = |k: &SigningSecret| head_keys.contains(&k.verifying_key().to_bytes());
    if held.iter().any(|(k, _)| at_head(k)) {
        let (mut keys, rest): (Vec<_>, Vec<_>) = held.into_iter().partition(|(k, _)| at_head(k));
        keys.extend(rest);
        return keep(false, Some(UnreadCredentials { step: Some(head.id()), keys, head: head_keys, claims: Vec::new() }));
    }
    // its head is past its keys: it shows the secrets it holds (of no head epoch: a re-grant past
    // its head is found so) and tests its claim keys at its head (a grant or re-seal there)
    let claims = j.claims.to_vec();
    keep(true, (!held.is_empty() || !claims.is_empty()).then_some(UnreadCredentials { step: None, keys: held, head: head_keys, claims }))
}

#[derive(Clone)]
pub struct Unread {
    /// The units this node syncs.
    syncs: crate::set::SyncsFollow,
    /// Each S kept in a blind store (listed, or leaving and waiting).
    followed: BTreeSet<Unit>,
    judged: Effects<Unit, Kept>,
    kept: Stamped<Unit, Kept>,
}

impl Default for Unread {
    fn default() -> Self {
        Unread { syncs: Default::default(), followed: BTreeSet::new(), judged: Effects::new("unread: judged"), kept: Stamped::default() }
    }
}

impl std::fmt::Debug for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Unread").field("followed", &self.followed).finish_non_exhaustive()
    }
}

impl Unread {
    /// What S shows and tests while it is kept in a blind store (stamped read).
    pub fn credentials(&self, s: &Unit) -> Option<Arc<UnreadCredentials>> {
        self.kept.get(s).and_then(|k| k.credentials.clone())
    }

    /// Whether S is kept in a blind store here and stranded (stamped read).
    pub fn stranded(&self, s: &Unit) -> bool {
        self.kept.get(s).is_some_and(|k| k.stranded)
    }

    /// Keeps, or drops its copy at a head past its keys; whether anything another module reads
    /// changed.
    pub fn settle(&mut self, cx: &mut Cx) -> Result<bool> {
        let mut acted = false;
        for (s, _, now) in self.syncs.settle(cx.store) {
            match now {
                Some(Holding::Unread) => {
                    if self.followed.insert(s) {
                        self.judged.want(s);
                    }
                }
                // raised to read: no longer this module's (its store stays, a copy it dropped is
                // fetched anew, also when dropped before a restart); stopped: shredded
                _ => {
                    if now.is_some_and(|h| h.opens()) {
                        cx.store.set_unheld(&s, false)?;
                    }
                    if self.followed.remove(&s) {
                        self.judged.unwant(&s);
                        acted |= self.kept.remove(&s).is_some();
                    }
                }
            }
        }
        for s in self.judged.due() {
            if !self.followed.contains(&s) {
                self.judged.unwant(&s);
                continue;
            }
            let Some((_, k)) = self.judged.try_settle(&s, || judge_s(cx, &s))? else { continue };
            acted = true;
            // at a head past its keys its copy goes and it keeps nothing (§6)
            cx.store.set_unheld(&s, k.stranded)?;
            self.kept.insert(s, k);
        }
        Ok(acted)
    }
}

/// One S's judgement, reading its own keys only. At a head past its keys, its entries bound to the
/// head are taken first (spec/sync-store.md §3 Taking a claim); stranded still, it tests its
/// claim keys at the head.
fn judge_s(cx: &mut Cx, s: &Unit) -> Result<Kept> {
    let head = cx.store.head(s)?;
    let k = judge(&Judged { secrets: &cx.engine.kept_sync_secrets(s).local()?, head: head.as_deref(), claims: &[] });
    let Some(head) = head.filter(|_| k.stranded) else { return Ok(k) };
    let head_keys: Vec<[u8; 32]> = head.keys(RoleKey::Sync).iter().map(|k| k.to_bytes()).collect();
    let mut took = false;
    for b in cx.store.head_bound_entries(s)? {
        let (Some(e), Some(bytes)) = (cx.store.entry(s, &b)?, crate::store::blob_bytes(cx.engine, cx.store, &b)?) else { continue };
        let pages = crate::store::page_bytes(cx.engine, cx.store, &bytes)?;
        // a peer's entry: a refusal takes nothing
        took |= cx.engine.take_unread_entry(s, &b, &e.wrap, &bytes, &pages).isolate()?.is_some_and(|o| !matches!(o, osis_engine::sync::Opened::NotOpen));
        took |= cx.engine.kept_sync_secrets(s).local()?.iter().any(|(_, x)| head_keys.contains(&osis_crypto::role_key(RoleKey::Sync, x).verifying_key().to_bytes()));
        if took {
            break;
        }
    }
    // the head is a peer's: a refusal tests no claim key
    let claims = if took { Vec::new() } else { cx.engine.unread_claim_keys(s, &head).isolate()?.unwrap_or_default() };
    Ok(judge(&Judged { secrets: &cx.engine.kept_sync_secrets(s).local()?, head: Some(&head), claims: &claims }))
}
