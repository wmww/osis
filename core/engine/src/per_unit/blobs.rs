//! Bodies, sealing, wraps, stamps, deposits and role keys (spec/sync-store.md §1-§3, §5;
//! spec/crypto.md §4, §6): what a commit becomes under a unit, and the role keys a peer's head calls for.

use crate::sync::Unit;
use osis_base::memo::Memo;
use crate::engine::Engine;
use crate::error::{Error, Result};
use osis_commit::{CommitBlob, Envelope, Section};
use osis_base::{BlobId, CommitId, Role, Tid, Time};
use osis_crypto::{CryptoRngCore, Epoch, RoleKey, Secret32, SigningSecret};
use osis_keys::ThingEpochs;
use osis_blob::Head;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A held commit as one blob (spec/sync-judgement.md §1): every held part, each sealed to its thing
/// (`Engine::seal`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    pub commit: CommitId,
    /// Aspect indices, sorted: the parts a judgment reads. From `commit_bodies_under` those the
    /// unit's thing may read; from `body` every held part; from `part_body` the copied ones.
    pub parts: Vec<usize>,
    pub expires: Option<u64>,
    /// The header's blind (spec/crypto.md §4 Path entry).
    pub blind: [u8; 16],
    /// The opened form `[Header, signature, [Part*]]` of what the blob carries (every held part
    /// of the commit, or a copy's parts); empty from `commit_bodies_under` (`body_plaintext`).
    pub plaintext: Vec<u8>,
    /// Its wrap's fetch order (`fetch_order`).
    pub order: u64,
    /// A per-unit copy: `parts` in one section under the blob key (`Engine::seal_to`), never
    /// shared with another unit (spec/sync-judgement.md §1): a role commit with a part on a thing other
    /// than the unit's thing (its boxes give the readers that thing's secrets), or a part whose thing's
    /// read secret derives from neither the unit's thing nor a thing of its closure (a thing added from
    /// another thing's tree, read by role).
    pub to_unit: bool,
}

/// A wrap's fetch order (spec/crypto.md §4): 0 for a commit a judgment of other commits needs or a
/// purge request (what it names does not show first), else the commit's `ts`. Read only to order
/// this node's fetches.
pub fn fetch_order(h: &osis_commit::Header) -> u64 {
    let foundation = h.kind.is_role() || !h.purge.is_empty() || h.aspects.iter().any(|a| matches!(a.ak.as_str(), "created.0" | "retention^.0") || osis_schema::core_types::is_role_class(a.ak.as_str()));
    if foundation { 0 } else { h.ts.to_u64().max(1) }
}

/// A blob of a body: ID, bytes, key, prefix salt, the aspects its sections list and the parts
/// sealed into them.
pub struct Sealed {
    pub id: BlobId,
    pub blob: Vec<u8>,
    pub key: Secret32,
    pub salt: [u8; 16],
    pub ais: Vec<usize>,
    pub parts: Vec<usize>,
    /// The digests of the sections holding none of `parts` (copied verbatim, not opened here).
    pub unopened: crate::sync::SealedSet,
    /// Its seal (`crate::sync::BlobSeal`): `None` for an envelope framed as given
    /// (`frame_envelope`), whose section keys are not known here.
    pub seal: Option<Arc<crate::sync::BlobSeal>>,
    /// Its claim pages' bytes (spec/wire.md §5 Claim pages), in the order its blocks name them:
    /// logged under its unit before it.
    pub pages: Vec<Vec<u8>>,
}

/// A commit blob opened (`Engine::open_commit`): the opened form of the parts this node could
/// read, the commit, the aspects every section lists, and the sections left sealed (copied
/// verbatim into a fresh encryption).
pub struct OpenedBlob {
    pub plaintext: Vec<u8>,
    pub commit: CommitBlob,
    pub ais: Vec<usize>,
    /// Its prefix salt.
    pub salt: [u8; 16],
    pub sealed: Vec<Section>,
    /// The creation records minted in sections left sealed for a thing this node does not hold
    /// and has no record of (`Engine::section_opens`): learned alone, the rest of those sections
    /// unread.
    pub records: Vec<osis_base::CreationRecord>,
    /// Every section as it came, opened or not: what a fresh encryption of the commit copies
    /// verbatim (`Engine::seal`'s `extra`, spec/keys.md §17 Passing on).
    pub sections: Vec<Section>,
    /// A section opened under the blob key: a copy (`seal_to`), never copied into another
    /// encryption.
    pub copy: bool,
    /// Every section as a seal keeps it (`crate::sync::BlobSeal`).
    pub seals: Vec<osis_commit::SectionSeal>,
    /// Its prefix's claim blocks, as they came (`crate::sync::BlobSeal`).
    pub blocks: Vec<osis_blob::ClaimBlock>,
}

/// How a section opens here (`Engine::section_opens`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SectionOpens {
    Whole,
    /// Only the creation record minted there is taken.
    Record,
    Sealed,
}

impl OpenedBlob {
    /// The part indices of the opened parts.
    pub fn parts(&self) -> Vec<usize> {
        self.commit.parts.iter().map(|p| p.ai).collect()
    }
}

/// Frames an envelope: random salt and key, prefix from the header and the sections' aspects
/// (spec/sync-store.md §1, spec/wire.md §5).
pub fn frame_envelope(env: &Envelope, resolved: &osis_commit::Header, class: osis_blob::Class, rng: &mut dyn CryptoRngCore, from: &CommitBlob) -> Result<Sealed> {
    framed(osis_crypto::BlobKey::fresh(rng), env, None, resolved, class, rng, from, |_, _, _, _| Ok(Vec::new()))
}

/// `frame_envelope` under `key`, its sections as `seals` keeps them where known, carrying the
/// claim blocks `blocks` makes.
#[allow(clippy::too_many_arguments)]
fn framed(key: osis_crypto::BlobKey, env: &Envelope, seals: Option<Vec<osis_commit::SectionSeal>>, resolved: &osis_commit::Header, class: osis_blob::Class, rng: &mut dyn CryptoRngCore, from: &CommitBlob, blocks: impl FnOnce(&Secret32, &[u8; 16], &mut PageFrame<'_>, &mut dyn CryptoRngCore) -> Result<Vec<osis_blob::ClaimBlock>>) -> Result<Sealed> {
    let ais = env.ais();
    let salt = osis_blob::Prefix::random_salt(rng);
    let expiry = osis_commit::prefix_expiry(resolved, &ais).map(Time);
    // a claim page: the blob's prefix under the page's own salt, carrying its one block
    // (spec/wire.md §5 Claim pages)
    let mut pages = Vec::new();
    let blocks = {
        let blob_key = key.secret().clone();
        let mut frame = |ps: &[u8; 16], b: &osis_blob::ClaimBlock| -> std::result::Result<BlobId, osis_blob::Error> {
            let prefix = osis_blob::Prefix::new(*ps, expiry)?.with_class(class);
            let page = osis_blob::frame_page(prefix, b, &blob_key)?;
            let id = osis_blob::blob_id(&page);
            pages.push(page);
            Ok(id)
        };
        blocks(key.secret(), &salt, &mut frame, rng)?
    };
    let prefix = osis_blob::Prefix::new(salt, expiry)?.with_class(class).with_blocks(blocks.clone())?;
    let (key, blob) = osis_blob::frame_under(key, &prefix, &env.encode())?;
    let parts: Vec<usize> = from.parts.iter().filter(|p| ais.contains(&p.ai)).map(|p| p.ai).collect();
    let unopened = env.sections.iter().filter(|s| !s.ais.iter().any(|ai| parts.contains(ai))).map(|s| s.digest()).collect();
    let seal = seals.map(|sections| Arc::new(crate::sync::BlobSeal { len: blob.len() as u64, key: key.clone(), sections, blocks }));
    Ok(Sealed { id: osis_blob::blob_id(&blob), blob, key, salt, ais, parts, unopened, seal, pages })
}

/// Frames one claim page of the blob being framed and gives its blob ID (`framed`).
pub(crate) use osis_blob::PageFrame;

/// A unit as `Engine::commit_bodies_under` sees it: the unit (its thing's keys are its readers')
/// and its scope (`Engine::scope`), read whole once.
pub struct BodyCtx {
    pub unit: Unit,
    scope: std::sync::Arc<std::collections::BTreeSet<Tid>>,
}

impl BodyCtx {
    /// Whether the unit's scope holds `t`.
    pub(crate) fn holds(&self, t: &Tid) -> bool {
        self.scope.contains(t)
    }

    /// Whether a commit (its `View`) may have bodies under this unit.
    pub(crate) fn touches(&self, v: &crate::engine::View) -> bool {
        v.aspects.iter().any(|a| self.holds(&a.tid))
    }
}

/// The role keys this node holds for a head (spec/sync-store.md §2, spec/sync-store.md §6).
#[derive(Clone, Default)]
pub struct HeadKeys {
    /// Opens (any held secret, spec/keys.md §11 Blocked: opening is not encrypting under).
    pub sync: Option<SigningSecret>,
    /// Stamps and deletes (an established epoch).
    pub write: Option<SigningSecret>,
    /// Deposits (any held secret of the sync key's epoch).
    pub deposit: Option<SigningSecret>,
    /// The head's epoch per role where held: sync, write.
    pub epochs: [Option<Epoch>; 2],
}

impl HeadKeys {
    /// What tells two apart: the public keys and the rest.
    fn public(&self) -> ([Option<osis_crypto::VerifyingKey>; 3], [Option<Epoch>; 2]) {
        ([&self.sync, &self.write, &self.deposit].map(|k| k.as_ref().map(SigningSecret::verifying_key)), self.epochs)
    }
}

impl PartialEq for HeadKeys {
    fn eq(&self, o: &HeadKeys) -> bool {
        self.public() == o.public()
    }
}

impl std::fmt::Debug for HeadKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.public().fmt(f)
    }
}

/// The held epoch of role key `l`'s role whose key is `pk` (`keys`: `key_epochs` of `e`), with
/// that key and whether that secret may be encrypted under (not reading-only, spec/keys.md §9 Established and current).
fn matching(keys: &BTreeMap<[u8; 32], Epoch>, e: &ThingEpochs, l: RoleKey, pk: &osis_crypto::VerifyingKey) -> Option<(Epoch, SigningSecret, bool)> {
    let ep = *keys.get(&pk.to_bytes())?;
    let r = e.role(l.role());
    Some((ep, osis_crypto::role_key(l, r.reading_secret(&ep)?), r.secret(&ep).is_some()))
}

/// The epoch of each secret of role key `l`'s role held in `e` (reading-only included) by the key
/// it derives, the newest where two derive one (`osis_keys::registered_key`, found by lookup).
pub(crate) fn key_epochs(e: &ThingEpochs, l: RoleKey) -> BTreeMap<[u8; 32], Epoch> {
    let mut out = BTreeMap::new();
    for (ep, s) in e.role(l.role()).held_newest_first() {
        out.entry(osis_crypto::role_key(l, s).verifying_key().to_bytes()).or_insert(ep);
    }
    out
}

/// `key_epochs` of a thing's epochs per role key.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RoleKeyEpochs {
    sync: BTreeMap<[u8; 32], Epoch>,
    write: BTreeMap<[u8; 32], Epoch>,
}

/// A derived write epoch's hops up its record chain, each (thing, salt), and the random epoch
/// they end at (`Core::write_hops`).
type Hops = (Vec<Tid>, (Tid, Epoch));

/// Whether role `role` of `a` is blocked for `who` (its node thing, or a link key it signs as) by
/// `walk` (`Engine::wrap_blocked`): by its roles (`rotation::blocked_roles_of`) and, encrypting,
/// while `who` holds a grant on `a` it may finalize (spec/permissions.md §2.3 Finalize: the
/// finalize goes before its next commit encrypting under `a`).
pub(crate) fn encrypt_blocked_in(tx: &mut crate::engine::Tx<'_>, who: &Tid, a: &Tid, walk: crate::rotation::Walk, role: Role) -> Result<bool> {
    // the roles at now it reads (`finalizable`, `may_rotate`) hold until the clock reaches the
    // next `until` or role commit in the components of `a` and `who`'s account
    let _horizon = tx.core.bound_to_horizon([*a, *who].into_iter());
    if matches!(walk, crate::rotation::Walk::Encrypt) && !crate::flows::grants::finalizable(tx.core, who, a).is_empty() {
        return Ok(true);
    }
    Ok(crate::rotation::blocked_roles_of(tx, who, a, walk)?.contains(&role))
}

impl crate::engine::Core {
    /// The read epoch of `t` that content commit `h`, this node's own, names for it (spec/wire.md
    /// §4 `WriteEpoch`, named by `write::write_epoch`), with its secret: its own encryptions of
    /// the parts go under it whatever moved since the write (spec/keys.md §11 Writing), or not at
    /// all once its secret is gone. Its newest current epoch held, unless epochs moved since; else
    /// found among those held.
    pub(crate) fn written_under(&self, h: &osis_commit::Header, t: &Tid) -> Option<(Epoch, Secret32)> {
        let w = h.epoch_of(t)?;
        let e = self.epochs(t)?;
        let re = &e.read;
        let names = |ep: &Epoch| self.derivation(t, Role::Read, ep, true) == (w.chain.clone(), w.epoch);
        let ep = osis_keys::wrap_epoch(re).filter(names).or_else(|| re.held().map(|(ep, _)| ep).find(names))?;
        Some((ep, re.secret(&ep)?.secret().clone()))
    }

    /// The derivation of epoch `e` of role `r` of thing `t` (spec/keys.md §3 Derived epochs): its
    /// derivation list, per hop up the record chain while the epoch is derived the mint admin,
    /// nearest first (at most `MAX_CHAIN_DEPTH`), and the epoch it ends at, of the list's last
    /// thing (`t` where it is empty). `frozen`: a frozen epoch ends it too, as the random epoch every
    /// node judges it (spec/keys.md §3 Freezing), whether this node derives it or not.
    pub(crate) fn derivation(&self, t: &Tid, r: Role, e: &Epoch, frozen: bool) -> (Vec<Tid>, Epoch) {
        let mut out = Vec::new();
        let (mut t, mut e) = (*t, *e);
        while out.len() < osis_base::format::MAX_CHAIN_DEPTH {
            let Some(d) = self.epochs(&t).and_then(|x| x.role(r).get(&e).filter(|i| !(frozen && i.is_frozen())).and_then(|i| i.derived)) else { break };
            let Some(m) = self.mint_admin(&t) else { break };
            out.push(m);
            (t, e) = (m, d);
        }
        (out, e)
    }

    /// `key_epochs` of `g`'s epochs per role key: a derivation per held secret once per change of
    /// `g`'s epochs (`memo`), not per head asked of it. Write keys by `write_key`.
    pub(crate) fn role_key_epochs(&self, g: &Tid) -> Arc<RoleKeyEpochs> {
        self.role_key_epochs.get(g, || {
            let Some(e) = self.epochs(g) else { return Arc::default() };
            let mut write = BTreeMap::new();
            for (ep, s) in e.write.held_newest_first() {
                if let Some(k) = self.write_key(g, &ep, s.secret()) {
                    write.entry(k.verifying_key().to_bytes()).or_insert(ep);
                }
            }
            Arc::new(RoleKeyEpochs { sync: key_epochs(&e, RoleKey::Sync), write })
        })
    }

    /// The derivation hops of `t`'s write epoch `ep` up its record chain while it is derived
    /// (spec/keys.md §3 Derived epochs), nearest first, each the thing, with the random
    /// epoch they end at (thing, epoch).
    fn write_hops(&self, t: &Tid, ep: &Epoch) -> Option<Hops> {
        let (mut hops, mut at) = (Vec::new(), (*t, *ep));
        while let Some(d) = self.epochs(&at.0).and_then(|e| e.write.get(&at.1).and_then(|i| i.derived)) {
            if hops.len() >= osis_base::format::MAX_CHAIN_DEPTH {
                return None;
            }
            hops.push(at.0);
            at = (self.mint_admin(&at.0)?, d);
        }
        Some((hops, at))
    }

    /// The write key of `t`'s write epoch `ep`, `s` its secret (spec/sync-store.md §2): a random
    /// epoch's from its secret; a derived one's additively from its epoch of the mint admin's
    /// (spec/keys.md §3 Derived epochs, Write key), whose secret this node then holds.
    pub(crate) fn write_key(&self, t: &Tid, ep: &Epoch, s: &Secret32) -> Option<SigningSecret> {
        let (hops, (top, at)) = self.write_hops(t, ep)?;
        if hops.is_empty() {
            return Some(osis_crypto::role_key(RoleKey::Write, s));
        }
        let e = self.epochs(&top)?;
        let mut k = osis_crypto::role_key(RoleKey::Write, e.write.reading_secret(&at)?.secret());
        for x in hops.iter().rev() {
            k = k.derive(x).ok()?;
        }
        Some(k)
    }
}

impl Engine {
    /// The body of a held commit: its header, blind and expiry, every held part, the opened form
    /// as the plaintext. `None`: not held, or no part of it held (a lasting header is
    /// `commit_bodies_under`'s).
    pub fn body(&mut self, c: &CommitId) -> Result<Option<Body>> {
        let id = *c;
        let Some(blob) = self.read(|tx| tx.get_commit(&id))? else { return Ok(None) };
        if blob.parts.is_empty() {
            return Ok(None);
        }
        let resolved = self.resolved_header(&blob);
        Ok(Some(Body {
            commit: id,
            parts: blob.parts.iter().map(|p| p.ai).collect(),
            expires: osis_commit::blob_expiry(&resolved),
            blind: blob.header.blind,
            plaintext: blob.encode(),
            order: fetch_order(&resolved),
            to_unit: false,
        }))
    }

    /// The applied (resolved) header of a held commit whose stored header lists go by link,
    /// else the stored one.
    pub(crate) fn resolved_header(&self, blob: &CommitBlob) -> std::sync::Arc<osis_commit::Header> {
        match self.core.ix.commits.get(&blob.id()) {
            Some(m) if !blob.header.is_resolved() => m.header.clone(),
            _ => std::sync::Arc::new(blob.header.clone()),
        }
    }

    /// Seals a body's parts (`b.parts` alone) as a copy (spec/sync-judgement.md §1): a fresh blob of one
    /// section under its own blob key (spec/wire.md §4; a header-only copy of a split commit
    /// destroying a thing: one section of no part carrying that thing's path key), so
    /// whoever opens a wrap of it reads it: a certificate copy, wrapped under every unit needing exactly those parts, or a per-unit
    /// copy (`Body::to_unit`).
    pub fn seal_to(&mut self, b: &Body, class: osis_blob::Class, rng: &mut dyn CryptoRngCore) -> Result<Option<Sealed>> {
        let pt = self.body_plaintext(b)?;
        if pt.is_empty() {
            return Ok(None);
        }
        osis_base::costs::count("copy sealed", 1);
        let c = osis_commit::rewrite(&CommitBlob::decode_stored(&pt)?, |ai| !b.parts.contains(&ai));
        let resolved = self.resolved_header(&c);
        let key = osis_crypto::BlobKey::fresh(rng);
        let (env, seals) = if c.parts.is_empty() {
            osis_commit::seal_header_only_keyed(&c, &resolved, key.secret(), rng)?
        } else {
            osis_commit::seal_commit_keyed(&c, &resolved, |_| (), |_, _| Some((key.secret().clone(), Vec::new())), &[], rng)?
        };
        framed(key, &env, Some(seals), &resolved, class, rng, &c, |_, _, _, _| Ok(Vec::new())).map(Some)
    }

    /// The derivation list of epoch `e` of role `r` of thing `t` a section sealed under it lists
    /// (spec/wire.md §4 Section, `Core::derivation`).
    fn section_chain(&self, t: &Tid, r: Role, e: &Epoch) -> Vec<Tid> {
        self.core.derivation(t, r, e, false).0
    }

    /// The secrets that open a section of thing `t` derived down its derivation list `chain` from
    /// the read and sync epochs held of each thing on it (spec/wire.md §4: a reader that lacks
    /// `t`'s record derives through the list): read secrets with their roles secrets, and sync
    /// roles secrets.
    fn derived_through(&self, t: &Tid, chain: &[Tid]) -> Vec<Secret32> {
        let mut out: Vec<Secret32> = Vec::new();
        for (i, m) in chain.iter().enumerate() {
            let Some(e) = self.epochs(m) else { continue };
            for r in [Role::Read, Role::Sync] {
                for (_, s) in e.role(r).held() {
                    let mut s = s.secret().clone();
                    // each hop from `chain[i]` down to `t`, the thing below it deriving
                    for k in (0..=i).rev() {
                        let below = k.checked_sub(1).and_then(|j| chain.get(j)).map_or(*t, |h| *h);
                        s = osis_crypto::thing_role_secret(&s, r, &below);
                    }
                    let roles = osis_crypto::roles_secret(&s);
                    for x in if r == Role::Read { vec![s, roles] } else { vec![roles] } {
                        if !out.iter().any(|y| y.expose() == x.expose()) {
                            out.push(x);
                        }
                    }
                }
            }
        }
        out
    }

    /// Seals a body as a fresh blob (spec/sync-judgement.md §1, spec/wire.md §4; a fresh blob key,
    /// salt and blob ID): one section per thing (its role parts, `osis_schema::core_types::under_roles`, in one of their own under
    /// the epoch's roles secret, spec/keys.md §7 Roles secrets) among the commit's held parts that may go under
    /// an epoch of this node's choosing (`opened::passes_on`, spec/keys.md §17 Passing on), each
    /// under that thing's read secret (`wrap_secret`: the newest current epoch, a rotation's under the epoch it
    /// supersedes); for the other parts the sections of `extra` (held sections of the commit,
    /// opened or not) copied verbatim where none of their parts is held stripped or dropped. A part neither covers
    /// is left out (one another wrote that this node read only under an epoch not established
    /// here; a thing's own record, whose current secret it lacks, which travels as a
    /// certificate copy), unless the body needs it (`b.parts`): then `None`, nothing is sealed
    /// now. A derived epoch sealed under is noted (`note_sealed`, spec/keys.md §9 Current).
    pub fn seal(&mut self, b: &Body, class: osis_blob::Class, extra: &[Section], rng: &mut dyn CryptoRngCore) -> Result<Option<Sealed>> {
        let pt = self.body_plaintext(b)?;
        if pt.is_empty() {
            return Ok(None);
        }
        let c = CommitBlob::decode_stored(&pt)?;
        let resolved = self.resolved_header(&c);
        let things: Vec<Tid> = resolved.aspects.iter().map(|a| a.tid).collect();
        let roles: Vec<bool> = resolved.aspects.iter().map(|a| osis_schema::core_types::under_roles(a.ak.as_str())).collect();
        let id = c.id();
        // a held section goes as it came only where none of its parts strips here (a purge's or
        // an expiry's leftover, one dropped as covered under purge on replace: `bodies::strips`)
        let whole: Vec<Section> = {
            let m = self.core.ix.commits.get(&id);
            extra.iter().filter(|s| s.ais.iter().all(|ai| m.is_none_or(|m| !crate::sync::bodies::strips(m, *ai)))).cloned().collect()
        };
        // per thing, every part of it here: its sections' epoch is chosen from them all (a
        // rotation's roles.0 section goes under the epoch it supersedes too)
        let mut of_thing: std::collections::BTreeMap<Tid, Vec<usize>> = std::collections::BTreeMap::new();
        for p in &c.parts {
            if let Some(t) = things.get(p.ai) {
                of_thing.entry(*t).or_default().push(p.ai);
            }
        }
        let (env, seals) = osis_commit::seal_commit_keyed(
            &c,
            &resolved,
            |ai| (things.get(ai).copied(), roles.get(ai).copied().unwrap_or(false)),
            |(t, is_roles), parts| {
                let t = (*t)?;
                // role parts in a section of their own under the sync roles secret
                // (spec/keys.md §7, Roles secrets)
                let role = if *is_roles { Role::Sync } else { Role::Read };
                let (e, k) = self.section_secret(&id, &resolved, &t, of_thing.get(&t)?, parts, role)?;
                Some((k, self.section_chain(&t, role, &e)))
            },
            &whole,
            rng,
        )?;
        // its claims (spec/sync-store.md §3 Claim block): a fresh encryption of a body, never a copy
        let boxing = self.boxing(&c, &resolved, &seals)?;
        let s = framed(osis_crypto::BlobKey::fresh(rng), &env, Some(seals), &resolved, class, rng, &c, |k, salt, frame, rng| self.claim_blocks(&boxing, k, salt, frame, rng))?;
        if b.parts.iter().any(|p| !s.parts.contains(p)) {
            return Ok(None);
        }
        Ok(Some(s))
    }

    /// The epoch and secret a fresh encryption's section of commit `id` (header `h`) holding
    /// `parts` on thing `t` goes under (`of_thing`: every held part of `id` on `t`, which choose
    /// the epoch, `epoch_under`). A write goes under this node's epoch only where
    /// `opened::passes_on` (its invariant and the floor clause, at that epoch's floor), else as a
    /// held section of it or not at all (`None`). A section carries no header, so the header's
    /// gate is the wrap's alone (`wrap_under`): a commit's sections cost its parts once each.
    /// This node's own content goes under the write epoch its header names (`written_under`).
    /// `seal` and `may_log` alike.
    pub(crate) fn section_secret(&mut self, id: &CommitId, h: &osis_commit::Header, t: &Tid, of_thing: &[usize], parts: &[usize], role: Role) -> Option<(Epoch, Secret32)> {
        let own = self.core.ix.commits.get(id).is_some_and(|m| m.origin == crate::events::Origin::Local) || h.ephemeral == Some(osis_commit::EphClass::Relay);
        let (e, k) = match role == Role::Read && own && h.epoch_of(t).is_some() {
            true => self.core.written_under(h, t)?,
            false => self.epoch_under(t, Some((id, of_thing)), role).ok().flatten()?,
        };
        let floor = if role == Role::Read { self.core.read_floor(t, &e) } else { 0 };
        if !self.passes_on_all(id, h, parts, floor).ok()? {
            return None;
        }
        Some((e, k))
    }

    /// Opens a commit blob (spec/wire.md §4): each section under the read secrets of its thing
    /// (own, or derived from its mint admin's; `opening_secrets_of`, newest first), those derived through
    /// the derivation chain the section lists (the thing's record may be inside the section) and
    /// the blob key (a copy's, `seal_to`), the rest left sealed; checks the prefix against the
    /// header and the sections' aspects (spec/commits.md §4).
    pub fn open_commit(&mut self, blob: &[u8], key: &Secret32) -> Result<OpenedBlob> {
        self.open_commit_by(blob, key, &[])
    }

    /// `open_commit`, also opening a section by a section key of `section_keys` (a claim's,
    /// spec/sync-store.md §3 Taking a claim), whatever it holds of its thing.
    pub(crate) fn open_commit_by(&mut self, blob: &[u8], key: &Secret32, section_keys: &[Secret32]) -> Result<OpenedBlob> {
        let (prefix, pt) = osis_blob::open_commit(blob, key)?;
        let env = Envelope::decode(&pt)?;
        let id = env.id();
        // linked header lists: resolved from held blobs when they are here, else the sections
        // stay sealed (no aspect names a thing yet) and the prefix's commitment groups, which
        // need the lists, go unchecked
        let header: Option<std::sync::Arc<osis_commit::Header>> = match self.core.ix.commits.get(&id) {
            Some(m) if !env.header.is_resolved() => Some(m.header.clone()),
            _ if env.header.is_resolved() => Some(std::sync::Arc::new(env.header.clone())),
            _ => self.held_resolved(env.header.clone()).map(std::sync::Arc::new),
        };
        let ais = env.ais();
        // its expiry is the commit's (spec/sync-store.md §1), from the header's own fields, checked
        // whether or not its lists resolve here: a blob framed under another expiry is no
        // encryption of the commit (it would outlive the commit, or expire with a smaller blob
        // dropped beside it as losing as needed)
        if prefix.expiry() != osis_commit::prefix_expiry(&env.header, &ais).map(Time) {
            return Err(Error::BadInput("blob prefix expiry is not its commit's"));
        }
        if let Some(h) = &header {
            if ais.iter().any(|ai| *ai >= h.aspects.len()) {
                return Err(Error::BadInput("part index out of range"));
            }
            if !prefix.agrees(osis_commit::prefix_expiry(h, &ais).map(Time), osis_blob::Class::of_marker(h.ephemeral)) {
                return Err(Error::BadInput("blob prefix disagrees with its header"));
            }
        }
        let thing_of = |sec: &Section| header.as_ref().and_then(|h| sec.ais.first().and_then(|ai| h.aspects.get(*ai)).map(|a| a.tid));
        let opens = |sec: &Section| header.as_ref().map_or(SectionOpens::Whole, |h| self.section_opens(h, sec));
        let own = |sec: &Section| -> Vec<Secret32> {
            let t = thing_of(sec);
            let mut v: Vec<Secret32> = t.map(|t| self.opening_secrets_of(&t)).unwrap_or_default();
            if let Some(t) = t {
                v.extend(self.derived_through(&t, &sec.chain));
            }
            v
        };
        // a section of a thing not held here opens under the blob key alone (a copy's, whose
        // parts the unit's own readers judge); the record of one whose record is not held is
        // taken alone (spec/sync-judgement.md §1 Sealed sections)
        let mut records = Vec::new();
        let opened = env.open_by(|sec| {
            let mut v = match opens(sec) {
                SectionOpens::Whole => own(sec),
                SectionOpens::Record => {
                    if let Some(h) = &header
                        && let Ok(Some(c)) = sec.open(&id, h.is_split(), &own(sec))
                    {
                        // a record proves itself by its tid: its thing's path is not read
                        let parts = c.parts.into_iter().filter(|p| h.aspects.get(p.ai).is_some_and(|a| a.ak.as_str() == osis_commit::retention::CREATED)).collect();
                        let c = CommitBlob { header: (**h).clone(), sigs: env.sigs.clone(), parts, keys: Default::default() };
                        records.extend(crate::apply::carried_records(h, &c, &id).into_values());
                    }
                    Vec::new()
                }
                SectionOpens::Sealed => Vec::new(),
            };
            v.push(key.clone());
            v
        }, section_keys)?;
        let copy = opened.by.iter().any(|b| b.as_ref() == Some(key));
        // the epoch each section under a read secret opened under (`per_unit::opened`)
        if let Some(h) = &header {
            let mut under = Vec::new();
            for (sec, by) in env.sections.iter().zip(&opened.by) {
                let (Some(t), Some(by)) = (thing_of(sec), by) else { continue };
                if by == key {
                    continue;
                }
                let Some((e, _)) = self.read_epochs(&t).into_iter().find(|(_, s)| **s == *by) else { continue };
                under.push((t, e, opened.commit.parts.iter().filter(|p| sec.ais.contains(&p.ai)).collect::<Vec<_>>()));
            }
            self.note_opened(h, &under);
        }
        Ok(OpenedBlob { plaintext: opened.commit.encode(), commit: opened.commit, ais, salt: *prefix.salt(), sealed: opened.sealed, records, sections: env.sections, copy, seals: opened.seals, blocks: prefix.blocks().to_vec() })
    }

    /// How a section of a commit blob of header `h` opens here (spec/sync-judgement.md §1
    /// Sealed sections): a role section, or one of a thing this node holds (in its node closure) whole; one of
    /// a thing it does not hold stays sealed, but for the record minted there of a thing whose
    /// record it lacks (not destroyed here), which it needs to judge whether a held strong
    /// brings the thing in. Opening content only of held things keeps a purged part from being
    /// read from a unit its purge request never reaches; a held blob opens again as its
    /// thing enters (`section_keys`).
    pub(crate) fn section_opens(&self, h: &osis_commit::Header, sec: &Section) -> SectionOpens {
        let Some(a) = sec.ais.first().and_then(|ai| h.aspects.get(*ai)) else { return SectionOpens::Whole };
        if osis_schema::core_types::under_roles(a.ak.as_str()) || self.holds_sections(&a.tid) {
            return SectionOpens::Whole;
        }
        if self.core.created(&a.tid).is_none() && !self.core.destroyed(&a.tid) {
            return SectionOpens::Record;
        }
        SectionOpens::Sealed
    }

    /// Whether this node opens thing `t`'s sections whole (`section_opens`): `t` is in its node
    /// closure.
    fn holds_sections(&self, t: &Tid) -> bool {
        self.core.ix.closure.holds(t)
    }

    /// Whether this node holds thing `t` whole: its content applies here (spec/commits.md §4
    /// Outside the node closure).
    pub fn held_whole(&self, t: &Tid) -> bool {
        crate::retention::needed::whole(&self.core, t)
    }

    /// What a held blob's sealed section of thing `t` awaits to open again (store `Follow`):
    /// whether this node opens `t`'s sections whole (`section_opens`), and `t`'s read secrets
    /// while it opens them at all (whole, or for a record it lacks).
    pub fn section_keys(&self, t: &Tid) -> (bool, Vec<Secret32>) {
        let whole = self.holds_sections(t);
        let opens = whole || self.core.created(t).is_none() && !self.core.destroyed(t);
        (whole, if opens { self.opening_secrets_of(t) } else { Vec::new() })
    }

    /// The plaintext of a body (`commit_bodies_under` leaves it out): the opened form of every
    /// held part of the commit; empty when the commit is not held any more.
    pub fn body_plaintext(&mut self, b: &Body) -> Result<Vec<u8>> {
        if !b.plaintext.is_empty() {
            return Ok(b.plaintext.clone());
        }
        let id = b.commit;
        let Some(c) = self.read(|tx| tx.get_commit(&id))? else { return Ok(Vec::new()) };
        // a lasting header (`commit_bodies_under`) carries no part
        if b.parts.is_empty() {
            return Ok(osis_commit::rewrite(&c, |_| true).encode());
        }
        Ok(c.encode())
    }

    /// What `commit_bodies_under` needs of a unit: the unit, its thing and its scope.
    pub fn body_ctx(&mut self, g: &Unit) -> Result<BodyCtx> {
        let scope = self.scope(g)?;
        Ok(BodyCtx { unit: *g, scope })
    }

    /// `Core::keys_open` of (`thing`, `t`), a read of its row (`Core::keys_opens`): what each body
    /// on `t` reads of whether `thing` reads it.
    pub(crate) fn opens_row(&mut self, thing: &Tid, t: &Tid) -> bool {
        let r: std::result::Result<_, std::convert::Infallible> = osis_base::memo::Cutoff::get_in(self, |e| &e.core.keys_opens, &(*thing, *t), |e, (a, t)| Ok(e.core.keys_open_row(a, t)));
        r.unwrap_or_else(|e| match e {})
    }

    /// The parts of held commit `c` among `parts` sealed below this node's floor
    /// (`rotation::floors::ReadFloor::below`), by their things' rows.
    pub(crate) fn parts_below_floor(&mut self, c: &CommitId, parts: impl IntoIterator<Item = usize>) -> std::collections::BTreeSet<usize> {
        let Some(v) = self.core.ix.commits.get(c).map(|m| m.view.clone()) else { return Default::default() };
        let mut out = std::collections::BTreeSet::new();
        for ai in parts {
            let Some(a) = v.aspects.get(ai) else { continue };
            if osis_schema::core_types::under_roles(a.ak.as_str()) {
                continue;
            }
            if self.core.created(&a.tid).is_some() && self.read_floor_row(&a.tid).is_some_and(|f| f.below(c))
            {
                out.insert(ai);
            }
        }
        out
    }

    /// `rotation::floors::read_floor` of thing `a`, a read of its row (`Core::read_floors`).
    fn read_floor_row(&mut self, a: &Tid) -> Option<crate::rotation::floors::ReadFloor> {
        let r: std::result::Result<_, std::convert::Infallible> = osis_base::memo::Cutoff::get_in(self, |e| &e.core.read_floors, a, |e, a| Ok(crate::rotation::floors::read_floor(&e.core, a)));
        r.unwrap_or_else(|e| match e {})
    }

    /// Brings the per-thing rows (`Core::thing_syncs`, `keys_opens`,
    /// `read_floors`) up to date, before the rows reading them are, so those move only when a
    /// per-thing value did (notes/engine.md, Per-key rows).
    pub(crate) fn follow_thing_rows(&mut self) -> Result<bool> {
        type Never = std::convert::Infallible;
        let moved = osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.thing_syncs, |e, t| e.thing_sync_now(t))?;
        let b = osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.keys_opens, |e, (a, t)| Ok::<_, Never>(e.core.keys_open_row(a, t)));
        let f = osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.read_floors, |e, a| Ok::<_, Never>(crate::rotation::floors::read_floor(&e.core, a)));
        Ok(moved | b.unwrap_or_else(|e| match e {}) | f.unwrap_or_else(|e| match e {}))
    }

    /// The parts of commit `id` (its held parts, or `parts`) the thing of `ctx` may read
    /// (spec/sync-judgement.md §1): those on things it may read.
    pub fn readable_parts(&mut self, ctx: &BodyCtx, id: &CommitId, parts: &[usize]) -> Vec<usize> {
        let Some(h) = self.core.ix.commits.get(id).map(|m| m.header.clone()) else { return Vec::new() };
        parts.iter().filter(|ai| h.aspects.get(**ai).is_some_and(|a| self.reads(ctx, &a.tid))).copied().collect()
    }

    /// The parts of copy `c`, opened under a unit of `g`, that the unit carries no more
    /// (spec/sync-judgement.md §1: a unit carries the parts its thing may read, and certificate
    /// copies of role-class parts on any thing): content (`is_content`) on a thing `g` may not
    /// read now, left by a
    /// removal since the per-unit copy was logged (spec/keys.md §15 Lost access). With any,
    /// `open_entry` takes none of the copy (`Opened::NotOpen`): those parts come from a body under
    /// their own thing's unit, which read fetches as missing once this node may hold it.
    /// Invariant: no part taken from a copy gives a node anything of a thing it cannot read now.
    /// Content is left out here; a role-class part is taken because each is judged as it is used:
    /// `secrets.0` boxes by `rotation::may_take_role` as they open; `roles.0`, `keys.0`,
    /// `listing.0` and `account.0` are certificate material.
    pub fn copy_stale(&self, g: &Tid, c: &CommitBlob) -> BTreeSet<usize> {
        let thing = *g;
        let h = &c.header;
        let stale = |a: &osis_commit::AspectEntry| osis_schema::core_types::is_content(a.ak.as_str()) && self.core.created(&a.tid).is_some() && !self.thing_reads(&thing, &a.tid);
        c.parts.iter().map(|p| p.ai).filter(|ai| h.aspects.get(*ai).is_some_and(stale)).collect()
    }


    /// Whether the thing of `ctx` may read `t` (spec/sync-judgement.md §1): its keys open `t`.
    pub(crate) fn reads(&mut self, ctx: &BodyCtx, t: &Tid) -> bool {
        self.opens_row(&ctx.unit.tid, t)
    }

    /// Whether `thing`'s keys open `t` (`Core::keys_open`): what its units carry.
    fn thing_reads(&self, thing: &Tid, t: &Tid) -> bool {
        self.core.keys_open(thing, t)
    }

    /// The parts of `h` a unit of `ctx`'s sync unit carries in its bodies (spec/sync-judgement.md
    /// §1): those on things of the sync unit its thing may read. A part on any other thing that
    /// evidence needs goes there as a certificate copy (spec/sync-judgement.md §2 Copies).
    pub fn body_carried(&mut self, ctx: &BodyCtx, h: &osis_commit::Header) -> std::collections::BTreeSet<usize> {
        h.aspects.iter().enumerate().filter(|(_, a)| ctx.holds(&a.tid) && self.reads(ctx, &a.tid)).map(|(i, _)| i).collect()
    }

    /// The body of commit `id` a unit of `ctx`'s sync unit must hold (spec/sync-judgement.md §1):
    /// with the parts its thing may read among those inside the sync unit,
    /// when there are any; else, for a lasting commit, its header alone.
    pub fn commit_bodies_under(&mut self, ctx: &BodyCtx, id: &CommitId) -> Result<Vec<Body>> {
        self.bodies_under(ctx, id, false)
    }

    /// `commit_bodies_under`, with `unheld` the parts not held included: missing ones
    /// (spec/sync-judgement.md §4 Dropped bodies: a part counting as never received again is
    /// still the body's, to fetch again) and dropped ones (§3: a body dropped here is may-hold,
    /// its entries leaving by the carriers rule, not at once): what the sync judgement reads
    /// (`sync_bodies`). A body of such parts alone has no plaintext.
    pub(crate) fn bodies_under(&mut self, ctx: &BodyCtx, id: &CommitId, unheld: bool) -> Result<Vec<Body>> {
        drop(osis_base::costs::span("pass: bodies of a commit"));
        let id = *id;
        let Some(h) = self.core.ix.commits.get(&id).map(|m| m.view.clone()) else { return Ok(Vec::new()) };
        if !ctx.touches(&h) {
            return Ok(Vec::new());
        }
        let inside = |ai: usize| h.aspects.get(ai).is_some_and(|a| ctx.holds(&a.tid));
        // the parts inside held as their bodies (what the record carries), with `unheld` the
        // missing and dropped ones: each part's hold read alone, so another part arriving or
        // dropping moves no body here
        let parts: Vec<usize> = match self.core.ix.commits.get(&id) {
            Some(m) => (0..m.parts()).filter(|ai| inside(*ai)).filter(|ai| match m.hold(*ai) {
                Some(crate::engine::Hold::Body { .. }) => true,
                Some(crate::engine::Hold::Missing(_) | crate::engine::Hold::Dropped(_)) => unheld,
                _ => false,
            }).collect(),
            None => Vec::new(),
        };
        let body = match parts.is_empty() {
            true => None,
            false => self.header(&id).map(|full| Body { commit: id, parts: Vec::new(), expires: osis_commit::blob_expiry(&full), blind: full.blind, plaintext: Vec::new(), order: fetch_order(&full), to_unit: false }),
        };
        let mut out = Vec::new();
        if let Some(mut b) = body {
            let readable = self.readable_parts(ctx, &id, &parts);
            if !readable.is_empty() {
                // judged on what the thing reads; the blob carries every held part (`body_plaintext`),
                // unless the unit's readers could not open a section of it: a per-unit copy
                // (spec/sync-judgement.md §1, `Body::to_unit`): a role commit on another thing (its
                // rotation, its grants), whose boxes are what gives
                // the readers that thing's secrets, so its own section cannot be under them
                // (certificate blobs are copies for the same reason), or a part whose thing's
                // secret neither derives from the thing's nor comes through the closure (a destroyed
                // thing's boxes went with it: its secrets come through nothing)
                let derivable = |ai: usize| h.aspects.get(ai).is_some_and(|a| self.core.created(&a.tid).is_some() && (a.tid == ctx.unit.tid || (ctx.holds(&a.tid) && !self.core.destroyed(&a.tid))));
                // (a `created.0` part carries no boxes: a records-only role commit is shared)
                let role_elsewhere = h.kind.is_role() && readable.iter().any(|ai| h.aspects.get(*ai).is_some_and(|a| a.tid != ctx.unit.tid && a.ak.as_str() != "created.0"));
                b.to_unit = role_elsewhere || readable.iter().any(|ai| !derivable(*ai));
                b.parts = readable;
                out.push(b);
            }
        }
        // nothing of it here and a lasting header on the unit's things: its header alone
        // (spec/history.md §8, spec/sync-judgement.md §3)
        let forever = |a: &crate::engine::AspectView| !h.memory && osis_commit::retention::fixed_purge_by(a.ak.as_str()).is_none() && crate::retention::history::of(&self.core, &a.tid, &a.ak).forever(h.ts);
        if out.is_empty() && (h.purges || h.aspects.iter().any(forever)) {
            let on = |core: &crate::engine::Core, t: &Tid| ctx.holds(t) && core.keys_open(&ctx.unit.tid, t);
            if self.run(|tx| crate::retention::lasting(tx, &id, &on))?
                && let Some(blind) = self.core.ix.commits.get(&id).map(|m| m.header.blind)
            {
                out.push(Body { commit: id, parts: Vec::new(), expires: None, blind, plaintext: Vec::new(), order: h.ts.to_u64().max(1), to_unit: false });
            }
        }
        Ok(out)
    }

    /// The secret a commit is wrapped under at a unit of `g` (spec/crypto.md §4): the read
    /// secret of the newest current read epoch held; a blob carrying a role part of the thing
    /// `g`'s secrets derive from (`osis_schema::core_types::under_roles`), the roles secret of
    /// the newest current sync epoch held, so every holder of the thing, a node keeping it
    /// unread included, opens it (spec/keys.md §7 Roles secrets). A commit giving epochs of
    /// that role (a rotation, a grant, a re-seal) goes under the newest epoch they supersede,
    /// never another (`giving_wrap_epoch`). `None`: no current secret held (stranded: nothing is
    /// logged), none of the superseded epochs held, or a part of `c` it carries this node may
    /// not pass on under an epoch of its choosing (spec/keys.md §17 Passing on).
    pub fn wrap_secret(&mut self, g: &Tid, c: Option<(&CommitId, &[usize])>) -> Result<Option<Secret32>> {
        let role = if c.is_some_and(|(c, parts)| self.carries_roles(g, c, parts)) { Role::Sync } else { Role::Read };
        Ok(self.wrap_under(g, c, role)?.map(|(_, k)| k))
    }

    /// The secret a certificate blob (a certificate copy, a header-only copy, a record blob:
    /// `cert`; `c` its commit and parts, if any) is wrapped under at a unit of
    /// `g` (spec/crypto.md §4 Who wraps under what). One a node keeping `g` unread reads
    /// (`Certs::walk`: the evidence of `g`'s role entries, its holders' public key records): the
    /// roles secret of its certificate epoch, the least epoch a held commit giving sync epochs whose evidence
    /// holds it is wrapped under (`cert_epochs`), else of the newest current sync epoch, so a
    /// holder any such commit removed opens all the evidence judging it needs, whatever rotated
    /// since. Any other (another thing's stub, keys or records): the roles secret of the read
    /// epoch a commit is wrapped under, which no holder of only sync opens. `None` where
    /// `wrap_secret` would wrap nothing.
    pub fn cert_wrap_secret(&mut self, g: &Tid, c: Option<(&CommitId, &[usize])>, cert: Cert<'_>) -> Result<Option<Secret32>> {
        Ok(self.cert_wrap_under(g, c, cert)?.map(|(_, s)| s))
    }

    /// Whether a certificate blob of `c` (its parts, if any) can be wrapped at a unit of `g`
    /// (`cert_wrap_secret` gives one): where the plain rule lets the node wrap, its certificate epoch's roles
    /// secret is held (a commit giving sync epochs is wrapped under one whose roles secret it
    /// holds; the newest current sync epoch's secret is held). Read without the certificate epochs, so what judges
    /// a body loggable moves with no other commit's evidence.
    pub fn cert_wraps(&mut self, g: &Tid, c: Option<(&CommitId, &[usize])>) -> Result<bool> {
        let role = match c {
            Some((id, parts)) => self.cert_role(g, Cert::Copy(id), parts)?,
            // a record blob: of either class
            None => return Ok(self.wrap_under(g, c, Role::Sync)?.is_some() || self.wrap_under(g, c, Role::Read)?.is_some()),
        };
        Ok(self.wrap_under(g, c, role)?.is_some())
    }

    /// The role whose epochs certificate `cert` of `g`'s units (carrying `parts` of its
    /// commit) goes under (`cert_wrap_secret`): sync where a node keeping `g` unread reads it
    /// (`Certs::walk`), else read. A kept unit carries no certificate the walk reads
    /// (`Engine::bodies_for`, `Engine::certificate_records`), so its are all read's.
    fn cert_role(&mut self, g: &Tid, cert: Cert<'_>, parts: &[usize]) -> Result<Role> {
        self.follow_certificates()?;
        let walk = self.core.certified.walk.get(&crate::sync::Unit::thing(*g)).cloned().unwrap_or_default();
        let walked = match cert {
            // the walk's excerpt on `g` itself (a readable excerpt): `g`'s role entries, which a node
            // keeping `g` unread reads
            Cert::Copy(id) if self.own_walk_excerpt(g, id, parts) => true,
            Cert::Copy(id) => walk.reads(id, parts),
            Cert::Records(rs) => rs.iter().all(|r| walk.records.contains(r)),
        };
        Ok(if walked { Role::Sync } else { Role::Read })
    }

    /// Whether `parts` of `c` are all of the walk's excerpt of `c` on `g` itself (`readable_excerpt`).
    fn own_walk_excerpt(&mut self, g: &Tid, c: &CommitId, parts: &[usize]) -> bool {
        let excerpt = self.excerpt_parts(c, g, crate::per_unit::certs::Excerpt::Evidence);
        !parts.is_empty() && parts.iter().all(|ai| excerpt.contains(ai))
    }

    /// `cert_wrap_secret` with the certificate epoch it wraps under.
    pub(crate) fn cert_wrap_under(&mut self, g: &Tid, c: Option<(&CommitId, &[usize])>, cert: Cert<'_>) -> Result<Option<(Epoch, Secret32)>> {
        let role = self.cert_role(g, cert, c.map(|x| x.1).unwrap_or_default())?;
        let Some((plain, _)) = self.wrap_under(g, c, role)? else { return Ok(None) };
        let Some(e) = self.epochs(g) else { return Ok(None) };
        if role == Role::Read {
            return Ok(e.read.checked_roles(&plain).map(|s| (plain, s)));
        }
        let under = self.cert_epoch(g, cert, plain)?;
        Ok(e.sync.checked_roles(&under).map(|s| (under, s)))
    }

    /// The certificate epoch of certificate `cert` at a unit of `g` (`cert_wrap_secret`), `plain` that of
    /// one no commit giving sync epochs needs: of a record blob's records, the least.
    pub(crate) fn cert_epoch(&mut self, g: &Tid, cert: Cert<'_>, plain: Epoch) -> Result<Epoch> {
        let ranks = self.cert_epochs(g)?;
        let least = |a: Epoch, b: Option<&Epoch>| b.copied().filter(|b| epoch_order(b) < epoch_order(&a)).unwrap_or(a);
        Ok(match cert {
            Cert::Copy(c) => least(plain, ranks.commits.get(c)),
            Cert::Records(rs) => rs.iter().fold(plain, |a, r| least(a, ranks.records.get(r))),
        })
    }

    /// The readable excerpt of role commit `c` on `g` (spec/sync-judgement.md §2 Certificate blobs):
    /// the walk's excerpt of `c` on `g` (its grant-class parts held), which goes also as a
    /// certificate copy at its certificate epoch under `g`'s thing unit where `c`'s body there is
    /// wrapped under an epoch that is neither it nor one it supersedes (directly or through
    /// earlier ones). `None` where `c` has no such parts, no certificate epoch, a body this node
    /// wraps under such an epoch, or wraps nothing now.
    ///
    /// Invariant (notes/convergence-design.md, Routes): a holder H opens every write E deciding
    /// its grant. The commit J giving H its grant is wrapped under an epoch H holds, and E, writing
    /// J's grant or a grant of J's path, is in J's evidence, so E's certificate epoch is at most
    /// J's wrap: E reaches H as its body or as this copy. Its inputs are signed commits held here
    /// (E's header and parts, the givers' boxes and evidence); a removed node forges none of them,
    /// and the copy is checked against E's header as any copy (spec/sync-judgement.md §2 Copies).
    pub(crate) fn readable_excerpt(&mut self, g: &Tid, c: &CommitId) -> Result<Option<crate::per_unit::Parts>> {
        #[cfg(test)]
        if READABLE_EXCERPTS_OFF.with(std::cell::Cell::get) {
            return Ok(None);
        }
        let Some(h) = self.header(c) else { return Ok(None) };
        if !h.kind.is_role() {
            return Ok(None);
        }
        let held = |e: &Self, ai: usize| e.core.ix.commits.get(c).is_some_and(|m| matches!(m.hold(ai), Some(crate::engine::Hold::Body { .. })));
        let excerpt: crate::per_unit::Parts = self.excerpt_parts(c, g, crate::per_unit::certs::Excerpt::Evidence).into_iter().filter(|ai| held(self, *ai)).collect();
        if excerpt.is_empty() {
            return Ok(None);
        }
        let Some(ce) = self.cert_epochs(g)?.commits.get(c).copied() else { return Ok(None) };
        // its body under the thing unit: every part of it on `g` held, wrapped as the plain rule
        // says (a commit giving epochs under one they supersede)
        let body: Vec<usize> = osis_commit::aspects_on(&h.aspects, g, |a| &a.tid).filter(|ai| held(self, *ai)).collect();
        let Some((under, _)) = self.wrap_under(g, Some((c, &body)), Role::Sync)? else { return Ok(None) };
        // a holder of an epoch holds every epoch it supersedes, directly or through earlier
        // ones (spec/keys.md §7 Roles secrets): a body under one of those reaches it as it is
        let Some(e) = self.epochs(g) else { return Ok(None) };
        let sync = e.role(Role::Sync);
        let mut below = BTreeSet::from([ce]);
        let mut stack = vec![ce];
        while let Some(x) = stack.pop() {
            for y in sync.get(&x).map(|i| i.superseded_epochs()).unwrap_or_default() {
                if below.insert(y) {
                    stack.push(y);
                }
            }
        }
        Ok((!below.contains(&under)).then_some(excerpt))
    }

    /// Per certificate of `g`'s units that the evidence of a held commit giving sync epochs of
    /// `g`'s independent holds (spec/validity.md §3 Evidence of a commit), the least epoch such a commit is wrapped under (`giving_wrap_epoch`): its certificate epoch
    /// (spec/crypto.md §4 Who wraps under what). Kept while nothing it read moved (`memo`): each
    /// such commit's evidence is walked once per change, never per blob sealed. The kept evidence
    /// is followed first: the memo's reads are its rows, which move only as it follows.
    pub(crate) fn cert_epochs(&mut self, g: &Tid) -> Result<Arc<CertEpochs>> {
        self.kept_evidence()?;
        Memo::get_in(self, |e| &e.core.cert_epochs, g, |e| e.cert_epochs_read(g).map(Arc::new))
    }

    fn cert_epochs_read(&mut self, g: &Tid) -> Result<CertEpochs> {
        let mut out = CertEpochs::default();
        if self.core.created(g).is_none() {
            return Ok(out);
        }
        let a = *g;
        let mut givers = BTreeSet::new();
        for ak in ["secrets.0", "keys.0"] {
            let Ok(ak) = osis_base::Ak::new(ak) else { continue };
            givers.extend(self.core.ix.by_aspect.get(&(a, ak)).into_iter().flatten().map(|(_, c)| *c));
        }
        for c in givers {
            let _s = osis_base::costs::span("certificate epochs: giver walked");
            // its parts on the thing held here, as its blob carries them
            let Some(m) = self.core.ix.commits.get(&c) else { continue };
            let parts: crate::per_unit::Parts = (0..m.parts()).filter(|ai| m.view.aspects.get(*ai).is_some_and(|x| x.tid == a) && matches!(m.hold(*ai), Some(crate::engine::Hold::Body { .. }))).collect();
            let GivingWrap::Under(ep) = self.giving_wrap_epoch(g, &c, Role::Sync)? else { continue };
            let ev = self.evidence_of(&c, &parts)?;
            for k in ev.commits.keys().chain(&ev.headers).chain(ev.mintings.keys()) {
                lower(&mut out.commits, *k, ep);
            }
            for r in &ev.records {
                lower(&mut out.records, *r, ep);
            }
        }
        Ok(out)
    }

    /// Whether these deltas of `c` hold a role part (`osis_schema::core_types::under_roles`) of `g`'s
    /// independent.
    fn carries_roles(&self, g: &Tid, c: &CommitId, parts: &[usize]) -> bool {
        if self.core.created(g).is_none() {
            return false;
        }
        let a = *g;
        let Some(h) = self.header(c) else { return false };
        parts.iter().filter_map(|ai| h.aspects.get(*ai)).any(|x| x.tid == a && osis_schema::core_types::under_roles(x.ak.as_str()))
    }

    /// `wrap_secret` with its epoch: `epoch_under`, where the commit's header may go under it.
    fn wrap_under(&mut self, g: &Tid, c: Option<(&CommitId, &[usize])>, role: Role) -> Result<Option<(Epoch, Secret32)>> {
        let Some((ep, k)) = self.epoch_under(g, c, role)? else { return Ok(None) };
        // the wrap gates the header, and a copy's whole content: under this node's epoch only
        // where the commit's header may go so, at that epoch's floor (`Engine::header_passes`,
        // spec/keys.md §17 Passing on: every part it carries is content of the header)
        if let Some((c, _)) = c
            && let Some(e) = self.epochs(g)
            && !self.header_passes(c, &super::opened::Wrapping { thing: *g, floor: e.role(role).floor(&ep) })?
        {
            return Ok(None);
        }
        Ok(Some((ep, k)))
    }

    /// The epoch this node encrypts parts `c` names (all on things under `g`'s independent, for a
    /// section; the blob's, for a wrap) under at `g`, and the secret: for role `Read` the read
    /// secret of the newest current read epoch held; for `Sync` (role parts, a blob carrying
    /// them, a certificate blob: spec/keys.md §7 Roles secrets) the roles secret of the newest
    /// current sync epoch held; a commit giving epochs of that role under one they supersede
    /// (`giving_wrap_epoch`); none under an epoch blocked here (`wrap_blocked`).
    fn epoch_under(&mut self, g: &Tid, c: Option<(&CommitId, &[usize])>, role: Role) -> Result<Option<(Epoch, Secret32)>> {
        let Some(e) = self.epochs(g) else { return Ok(None) };
        let re = e.role(role);
        let key = |ep: &Epoch| if role == Role::Sync { re.checked_roles(ep) } else { re.secret(ep).map(|s| s.secret().clone()) };
        let giving = match c {
            Some((c, parts)) if self.carries_secrets(g, c, parts) => match self.giving_wrap_epoch(g, c, role)? {
                GivingWrap::Plain => None,
                // a commit giving epochs goes under one they supersede or not at all (a holder
                // of one logs it)
                GivingWrap::Lacking => return Ok(None),
                GivingWrap::Under(ep) => match key(&ep) {
                    Some(k) => Some((ep, k)),
                    None => return Ok(None),
                },
            },
            _ => None,
        };
        let plain = || osis_keys::wrap_epoch(re).and_then(|ep| key(&ep).map(|k| (ep, k)));
        let Some((ep, k)) = giving.or_else(plain) else { return Ok(None) };
        // spec/keys.md §11 Encrypting under: wrapping is encrypting under the epoch, so none
        // while the thing's newest is blocked here; a giving commit is judged so too, not by the
        // superseded epoch it goes under (a rotation, once applied here, is that newest)
        if self.wrap_blocked(g, c.map(|x| x.0), role)? {
            return Ok(None);
        }
        Ok(Some((ep, k)))
    }

    /// Whether read of `a` is blocked here for a wrap of commit `c` (spec/keys.md §11 Encrypting
    /// under): a role commit, which goes as a certificate or as this node's own, by the logging
    /// walk (`Walk::Log`: through holders this node may rotate only, so a node that may
    /// not still logs what tells their rotators); anything else by the encrypting walk, and also
    /// while this node holds a grant on `a` it may finalize (spec/permissions.md §2.3 Finalize: the
    /// finalize goes before its next commit encrypting under `a`; the driver's role duties write
    /// it, `Engine::role_duty_due`).
    /// Kept per (thing, walk) (`Core::wrap_blocks`, `memo::Cutoff`): every body judged under a
    /// unit asks it, and what it reads (the thing's component whole) moves far more often
    /// than its answer.
    fn wrap_blocked(&mut self, a: &Tid, c: Option<&CommitId>, role: Role) -> Result<bool> {
        let walk = match c.and_then(|c| self.header(c)) {
            Some(h) if !h.kind.is_role() => crate::rotation::Walk::Encrypt,
            _ => crate::rotation::Walk::Log,
        };
        osis_base::memo::Cutoff::get_in(self, |e| &e.core.wrap_blocks, &(*a, walk, role), |e, (a, walk, role)| e.wrap_blocked_read(a, *walk, *role))
    }

    /// Whether content written under `a` now waits for a rotation (`wrap_blocked`'s encrypting
    /// walk), for tests.
    #[doc(hidden)]
    pub fn encrypt_blocked(&mut self, a: &Tid) -> Result<bool> {
        self.wrap_blocked_read(a, crate::rotation::Walk::Encrypt, Role::Read)
    }

    /// `wrap_blocked` read anew.
    pub(crate) fn wrap_blocked_read(&mut self, a: &Tid, walk: crate::rotation::Walk, role: Role) -> Result<bool> {
        self.read(|tx| {
            let who = tx.core.tid();
            encrypt_blocked_in(tx, &who, a, walk, role)
        })
    }

    /// Held read secrets of a thing, derived and random, newest first.
    /// Each epoch's roles secret follows its secret (spec/keys.md §7, Roles secrets), and one
    /// held without its secret stands alone.
    pub fn opening_secrets_of(&self, g: &Tid) -> Vec<Secret32> {
        self.opening_secrets_by_epoch(g).into_iter().map(|(_, s)| s).collect()
    }

    /// `opening_secrets_of`, each with its epoch.
    pub(crate) fn opening_secrets_by_epoch(&self, g: &Tid) -> Vec<(Epoch, Secret32)> {
        let v: Vec<(Epoch, Secret32)> = self.epochs(g).map(|e| e.opening()).unwrap_or_default();
        v
    }

    /// The epoch of `g` whose secret or roles secret opens wrap `wrap` of blob `b`, if one held does
    /// (`opening_secrets_by_epoch`): what a certificate blob's certificate epoch is read by (spec/crypto.md §4).
    pub(crate) fn wrap_opened_under(&self, g: &Tid, b: &BlobId, wrap: &[u8]) -> Option<Epoch> {
        self.opening_secrets_by_epoch(g).into_iter().find(|(_, s)| osis_crypto::unwrap(s, b, wrap).is_ok()).map(|(e, _)| e)
    }

    /// Whether these deltas of `c` hold the `secrets.0` or `keys.0` of `g`'s independent
    /// (only a blob carrying them takes the wrap of a commit giving read epochs, `giving_wrap_epoch`).
    pub fn carries_secrets(&self, g: &Tid, c: &CommitId, parts: &[usize]) -> bool {
        if self.core.created(g).is_none() {
            return false;
        }
        let a = *g;
        let Some(h) = self.header(c) else { return false };
        parts.iter().filter_map(|ai| h.aspects.get(*ai)).any(|x| x.tid == a && matches!(x.ak.as_str(), "secrets.0" | "keys.0"))
    }
    /// For a commit giving read epochs of `g`'s independent (its `secrets.0` delta boxes them, or
    /// its `keys.0` delta writes a read keyset: a rotation, a grant, a re-seal): the held epoch
    /// with the greatest n that they supersede (spec/crypto.md §4, Who wraps under what), never
    /// one they are, since a recipient may lack them; `Plain` where they are the thing's first
    /// epochs (superseding nothing: every other holder holds them, or nothing of it); `Lacking`
    /// where none is held (or the deltas, or what they supersede, are not held to tell).
    fn giving_wrap_epoch(&mut self, g: &Tid, c: &CommitId, role: Role) -> Result<GivingWrap> {
        if self.core.created(g).is_none() {
            return Ok(GivingWrap::Plain);
        }
        let a = *g;
        let Some(h) = self.header(c) else { return Ok(GivingWrap::Plain) };
        let id = *c;
        let mut given = BTreeSet::new();
        // each of `a`'s parts, held
        let mut reads = Vec::new();
        for ak in ["secrets.0", "keys.0"] {
            let Some(ai) = h.aspect_index(&a, ak) else { continue };
            match self.read(|tx| crate::apply::held_fragment(tx, &id, ai))? {
                Some(f) => reads.push((ak, f)),
                None => return Ok(GivingWrap::Lacking),
            }
        }
        for (ak, f) in reads {
            let epochs: Vec<std::result::Result<Epoch, osis_keys::Error>> = if ak == "keys.0" {
                let ks = crate::apply::keys::keys_write(&f).keysets.remove(&role);
                ks.map(|ks| osis_keys::aspects::from_schema(&ks.epoch)).into_iter().collect()
            } else {
                crate::apply::keys::secrets_write(&f).boxes.keys().filter(|k| k.role == role).map(|k| osis_keys::aspects::from_schema(&k.epoch)).collect()
            };
            for e in epochs {
                let Ok(e) = e else { return Ok(GivingWrap::Lacking) };
                given.insert(e);
            }
        }
        // the thing's first epochs (n 0) supersede nothing
        if given.iter().all(|e| e.n() == 0) {
            return Ok(GivingWrap::Plain);
        }
        let Some(epochs) = self.epochs(&a) else { return Ok(GivingWrap::Lacking) };
        // what it gives is established here first (spec/keys.md §9 Uses): a grant or
        // re-seal goes on from a node holding the rotation that made the epochs it boxes
        let re = epochs.role(role);
        if !given.iter().all(|e| re.is_established(e)) {
            return Ok(GivingWrap::Lacking);
        }
        // role parts go under the sync roles secret (spec/keys.md §7 Roles secrets); any other
        // part needs the read secret
        let held = |s: &Epoch| if role == Role::Sync { re.checked_roles(s).is_some() } else { re.secret(s).is_some() };
        // epochs superseding nothing (a thing's first, derived from the mint admin's or not) take
        // the plain rule
        if re.superseded_by(&given).is_some_and(|x| x.is_empty()) {
            return Ok(GivingWrap::Plain);
        }
        Ok(re.wrapped_under(&given, held).map_or(GivingWrap::Lacking, GivingWrap::Under))
    }

    /// The keys this node holds for `head` of a unit of `g` (spec/sync-store.md §2, §6): per
    /// role, of the first head key whose secret is held here; any held secret opens and deposits,
    /// stamps and deletes need an established epoch (spec/keys.md §9 Established and current).
    pub fn head_keys(&mut self, g: &Tid, head: &Head) -> Result<HeadKeys> {
        Memo::get_in(self, |e| &e.core.head_keys, &(*g, head.id()), |e| e.head_keys_derived(g, head))
    }

    fn head_keys_derived(&mut self, g: &Tid, head: &Head) -> Result<HeadKeys> {
        let mut k = HeadKeys::default();
        if let Some(e) = self.epochs(g) {
            let keys = self.core.role_key_epochs(g);
            if let Some((ep, s, _)) = head.keys(RoleKey::Sync).into_iter().find_map(|pk| matching(&keys.sync, &e, RoleKey::Sync, pk)) {
                k.sync = Some(s);
                k.deposit = e.sync.reading_secret(&ep).map(|s| osis_crypto::role_key(RoleKey::Deposit, s));
                k.epochs[0] = Some(ep);
            }
            if let Some((ep, w)) = self.head_write(g, &e, head) {
                k.write = w;
                k.epochs[1] = Some(ep);
            }
        }
        // kept unread: a held sync secret whose key the head bears
        if k.sync.is_none()
            && let Some((ep, s)) = self.core.unread(g).secrets.iter().find(|(_, s)| head.keys(RoleKey::Sync).iter().any(|pk| crate::per_unit::unread::sync_key(s) == pk.to_bytes()))
        {
            k.sync = Some(osis_crypto::role_key(RoleKey::Sync, s));
            k.deposit = Some(osis_crypto::role_key(RoleKey::Deposit, s));
            k.epochs[0] = Some(*ep);
        }
        Ok(k)
    }

    /// The epoch of a head write key held of `g`'s epochs `e`, and the key where this node stamps
    /// under it: stamps and deletes are encrypting under, never from a reading-only secret, and
    /// only in an established epoch.
    fn head_write(&self, g: &Tid, e: &ThingEpochs, head: &Head) -> Option<(Epoch, Option<SigningSecret>)> {
        let keys = self.core.role_key_epochs(g);
        let (ep, s, checked) = head.keys(RoleKey::Write).into_iter().find_map(|pk| {
            let ep = *keys.write.get(&pk.to_bytes())?;
            let s = self.core.write_key(g, &ep, e.write.reading_secret(&ep)?.secret())?;
            Some((ep, s, e.write.secret(&ep).is_some()))
        })?;
        Some((ep, (checked && self.established(g, e, Role::Write, &ep)).then_some(s)))
    }

    /// Whether `ep` of role `r` is established for `g` (spec/keys.md §9 Established and current), derived ones included.
    fn established(&self, _g: &Tid, e: &ThingEpochs, r: Role, ep: &Epoch) -> bool {
        e.role(r).is_established(ep)
    }
}

/// What a certificate blob carries, as its certificate epoch reads it (`Engine::cert_epoch`).
#[derive(Clone, Copy, Debug)]
pub enum Cert<'a> {
    /// A certificate or header-only copy of the commit.
    Copy(&'a CommitId),
    /// A record blob of these records.
    Records(&'a BTreeSet<Tid>),
}

/// The certificate epochs of the certificates of a thing's units that the evidence of a commit giving read
/// epochs holds (`Engine::cert_epochs`), by commit and by record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CertEpochs {
    pub commits: BTreeMap<CommitId, Epoch>,
    pub records: BTreeMap<Tid, Epoch>,
}

#[cfg(test)]
thread_local! {
    /// Tests: readable excerpts disabled on this thread (`Engine::readable_excerpt` gives none), so a
    /// differential shows what the rule decides.
    pub(crate) static READABLE_EXCERPTS_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The order certificate epochs are least by (spec/crypto.md §4): n, ties by lowest nonce.
pub(crate) fn epoch_order(e: &Epoch) -> (u64, [u8; 32]) {
    (e.n(), *e.nonce())
}

/// `m`'s certificate epoch at `k` lowered to `ep` where it is less (`epoch_order`).
fn lower<K: Ord>(m: &mut BTreeMap<K, Epoch>, k: K, ep: Epoch) {
    let at = m.entry(k).or_insert(ep);
    if epoch_order(&ep) < epoch_order(at) {
        *at = ep;
    }
}

/// The wrap a commit carrying `secrets.0` or `keys.0` of a thing takes (`giving_wrap_epoch`).
enum GivingWrap {
    /// It gives no read epoch, or only epochs superseding none: the plain rule.
    Plain,
    /// Under this epoch the read epochs it gives supersede.
    Under(Epoch),
    /// It gives read epochs superseding ones this node holds no secret of: not wrapped here.
    Lacking,
}

impl crate::engine::Core {
    /// `keys_open` of (`thing`, `t`) for its `keys_opens` row, the row noted under `t` (`opens_on`).
    fn keys_open_row(&mut self, thing: &Tid, t: &Tid) -> bool {
        self.opens_on.insert((*t, *thing));
        self.keys_open(thing, t)
    }

    /// The per-thing rows (`Core::thing_syncs`, `keys_opens`, `read_floors`,
    /// `admin_holds`)
    /// owned by `t` go: it left the held set (`sync::held::forget_thing`). A later read derives
    /// them anew. O(those rows).
    pub(crate) fn unfollow_thing_rows(&mut self, t: &Tid) {
        self.thing_syncs.unfollow(t);
        self.read_floors.unfollow(t);
        self.admin_holds.unfollow(t);
        let low = Tid::from_bytes([0; osis_base::format::TID_LEN]);
        for (_, x) in self.keys_opens.unfollow_from(&(*t, low), |k| k.0 == *t) {
            self.opens_on.remove(&(x, *t));
        }
        let on: Vec<(Tid, Tid)> = self.opens_on.range((*t, low)..).take_while(|k| k.0 == *t).copied().collect();
        for (x, a) in on {
            self.keys_opens.unfollow(&(a, x));
            self.opens_on.remove(&(x, a));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    

    // spec/keys.md §3 Derived epochs, spec/wire.md §4 Section: T minted with actor O, O with the
    // node, nothing of T rotated: T's epochs derive from O's random ones under the zero salt; a
    // section on T lists that hop, one on O (random) nothing.
    #[test]
    fn derives_through_a_mint_admin() {
        use crate::Mutation;
        let mut lp = crate::local_peer::LocalPeer::fresh(1, Time(1_700_000_000_000));
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let o = e.new_actor(me).unwrap();
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, o);
        m.set(t, &osis_base::Ak::new("x:a.0").unwrap(), &osis_base::Value::Int(1)).unwrap();
        e.commit(m).unwrap().unwrap();
        let of_o = e.core.epochs(&o).unwrap();
        let of_t = e.core.epochs(&t).unwrap();
        let (eo, et) = (of_o.read.newest().unwrap(), of_t.read.newest().unwrap());
        assert_eq!(of_t.read.get(&et).and_then(|i| i.derived), Some(eo));
        assert_eq!(e.section_chain(&t, Role::Read, &et), vec![o]);
        assert!(e.section_chain(&o, Role::Read, &eo).is_empty());
    }

    // spec/keys.md §7 Roles secrets, spec/crypto.md §4 Wrap: a role commit's role section and wrap go under
    // the sync roles secret, so a node holding only sync secrets of the thing opens them, and
    // the read secret does not: making it an actor (giving sync epochs: under the derived sync
    // epoch it supersedes) and a key grant (`signers.0`, a grant-class part the walk reads). Fails while
    // role parts go under a read epoch, or a key grant goes in a read section.
    #[test]
    fn role_parts_open_by_the_sync_secret_alone() {
        use crate::Mutation;
        let mut lp = crate::local_peer::LocalPeer::fresh(1, Time(1_700_000_000_000));
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, me);
        e.commit(m).unwrap().unwrap();
        let derived = e.core.epochs(&t).unwrap();
        let made = *e.set_actor(&t, true).unwrap().commits.last().unwrap();
        let own = e.core.epochs(&t).unwrap();
        let grant = osis_schema::core_types::Grant { role: osis_base::Role::Write, until: None, may_grant: false, retain: false, floor: None };
        let keyed = *e.grant_key(&t, &osis_base::SignKey([9; 32]), Some(&grant)).unwrap().commits.last().unwrap();
        for (c, epochs, ak) in [(made, derived, "keys.0"), (keyed, own, "signers.0")] {
            let body = e.body(&c).unwrap().unwrap();
            let sealed = e.seal(&body, osis_blob::Class::Durable, &[], &mut osis_crypto::SeededRng::from_u64(1)).unwrap().unwrap();
            let w = e.wrap_secret(&t, Some((&c, &body.parts))).unwrap().unwrap();
            let wrap = osis_crypto::wrap(&w, &sealed.id, &sealed.key, 0).unwrap();
            let sync: Vec<Secret32> = epochs.sync.held().map(|(_, s)| osis_crypto::roles_secret(s.secret())).collect();
            let read: Vec<Secret32> = epochs.read.held().flat_map(|(_, s)| [s.secret().clone(), osis_crypto::roles_secret(s.secret())]).collect();
            assert!(osis_blob::unwrap_any(read.iter(), &sealed.id, &wrap).is_none(), "a read secret opens the wrap ({ak})");
            let key = osis_blob::unwrap_any(sync.iter(), &sealed.id, &wrap).expect("the sync roles secret opens the wrap").1;
            let (_, pt) = osis_blob::open_commit(&sealed.blob, &key).unwrap();
            let env = Envelope::decode(&pt).unwrap();
            let h = e.header(&c).unwrap();
            let on = |s: &&Section| s.ais.iter().any(|ai| h.aspects.get(*ai).is_some_and(|a| a.tid == t && a.ak.as_str() == ak));
            let sections: Vec<&Section> = env.sections.iter().filter(on).collect();
            assert_eq!(sections.len(), 1, "one section holds {ak}");
            for s in sections {
                assert!(s.open(&c, false, &sync).unwrap().is_some(), "the sync roles secret opens the section of {ak}");
                assert!(s.open(&c, false, &read).unwrap().is_none(), "a read secret opens the section of {ak}");
            }
        }
    }

    // notes/node-closure.md (derived rows go with what they derive from): a node reads the
    // per-thing rows of its thing D, as a body on D does (how D syncs, its independent, whether
    // keys open it, and its own read floor and what its keys open), then releases D. Every
    // row D owns goes with it. Fails while those rows are never dropped.
    #[test]
    fn a_things_rows_go_with_it() {
        use crate::Mutation;
        let mut lp = crate::local_peer::LocalPeer::fresh(1, Time(1_700_000_000_000));
        let e = &mut lp.peers[0].engine;
        let n = e.tid();
        let mut m = Mutation::new();
        let d = e.new_thing(&mut m, n);
        m.set(d, &osis_base::Ak::new("x:a.0").unwrap(), &osis_base::Value::Int(1)).unwrap();
        e.commit(m).unwrap().unwrap();
        e.hold(osis_base::Strong(d)).unwrap();
        e.set_actor(&d, true).unwrap();
        e.thing_sync(&d).unwrap();
        e.opens_row(&n, &d);
        e.opens_row(&d, &n);
        e.read_floor_row(&d);
        let held = |e: &Engine| {
            let c = &e.core;
            [c.thing_syncs.follows(&d), c.keys_opens.follows(&(n, d)), c.keys_opens.follows(&(d, n)), c.read_floors.follows(&d)]
        };
        assert_eq!(held(e), [true; 4], "D's rows are followed");
        e.unhold(osis_base::Strong(d)).unwrap();
        let left = e.left_closure();
        e.released(&left).unwrap();
        e.settle_needs().unwrap();
        assert!(e.core.created(&d).is_none(), "D released: {}", e.why_kept(&d));
        assert_eq!(held(e), [false; 4], "D's rows went with it");
        assert!(e.core.opens_on.iter().all(|(t, a)| *t != d && *a != d), "nothing indexes D's rows");
    }

    // spec/keys.md §9 Established and current: a secret learned only from a pending or invalid commit is never
    // encrypted under; signing a stamp or delete is. A reading-only write or admin secret still
    // finds the head's epoch (opening, walking) but is not offered for signing.
    #[test]
    fn reading_only_head_secret_never_signs() {
        let e = Epoch::new(2, [2; 32]).unwrap();
        let s = Secret32::from_bytes([5; 32]);
        let mut a = ThingEpochs::default();
        a.write.set_reading_secret(e, s.clone(), osis_keys::Unchecked { author: Tid::from_bytes([1; 15]), commit: CommitId([1; 32]) });
        a.write.set_established(e, osis_keys::Provenance::Rotated);
        let pk = osis_crypto::role_key(RoleKey::Write, &s).verifying_key();
        let (ep, got, checked) = matching(&key_epochs(&a, RoleKey::Write), &a, RoleKey::Write, &pk).unwrap();
        assert_eq!((ep, got.verifying_key(), checked), (e, pk, false));
        a.write.set_secret(e, s.clone());
        assert!(matching(&key_epochs(&a, RoleKey::Write), &a, RoleKey::Write, &pk).unwrap().2);
    }
}
