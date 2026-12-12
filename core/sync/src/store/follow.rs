//! What the store follows (notes/sync-store.md): the units this node syncs
//! (`SyncsFollow`), the engine's caps, and the served head of each unit held here (spec/sync-store.md
//! §3, §5), each an `Effects` value, so a step costs what moved;
//! the entries that did not open, parked under the read secrets that may open them (`Parked`);
//! and the entries carrying a commit that pends here (`Carriers`).

use super::Store;
use crate::types::FromEngine;
use crate::types::Unit;
use osis_base::Tid;
use crate::set::SyncsFollow;
use crate::types::Result;
use osis_base::memo::{Effects, Feed, Removals};
use osis_base::{BlobId, CommitId, Time};
use osis_engine::Engine;
use osis_engine::sync::{Caps, Opened};
use osis_blob::Head;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone)]
pub struct Follow {
    set: SyncsFollow,
    caps: Effects<(), Arc<Caps>>,
    /// Per unit held here, its thing and its head.
    heads: Effects<(Unit, Tid), Option<Arc<Head>>>,
    /// Per awaited value, the read secrets it names, current or not, and whether they open its
    /// sections whole: what opens a parked entry.
    creds: Effects<Awaits, Keys>,
    /// Per entry of a unit read here, what it awaits (`awaits`, a verdict over stamped reads:
    /// the entry, what its blob opened to, its commit held or pending), judged again as any of
    /// that moves. Followed from the store's entry feed and S's start.
    parks: Effects<(Unit, BlobId), BTreeSet<Awaits>>,
    /// The entries parked under each value they await (notes/sync.md Arriving early): `parks`'
    /// verdicts as an index, so a value moving opens only what is parked under it.
    parked: Parked,
    entries: Option<Feed<(Unit, BlobId)>>,
    /// The blob rows no entry names judged again as their commit leaves the held and pending
    /// sets, or as they are noted (`Engine::unnamed_blob`).
    unnamed: Option<Unnamed>,
    /// The units pulled anew (`Store::anew_feed`): a pull anew fetches what is not held, so
    /// what is held and parked opens again here (spec/sync-judgement.md §4 Dropped bodies: it
    /// opens again each entry its store still holds).
    anew: Option<Feed<Unit>>,
    /// The units read here.
    read: BTreeSet<Unit>,
    carriers: Carriers,
}

/// The engine's cursors over what makes a blob row no entry names change its fate
/// (`Follow::unnamed`): the blob noted, its commit held or pending no more (forgotten with lost
/// access, its rows kept for its entries).
#[derive(Clone)]
struct Unnamed {
    unheld: Removals<CommitId>,
    unpending: Removals<CommitId>,
    noted: Feed<BlobId>,
}

impl Unnamed {
    fn new(engine: &Engine) -> Unnamed {
        Unnamed { unheld: engine.unheld_feed(), unpending: engine.unpending_feed(), noted: engine.blob_feed() }
    }

    /// The blobs moved since the last call.
    fn moved(&mut self, engine: &mut Engine) -> Result<BTreeSet<BlobId>> {
        let mut out: BTreeSet<BlobId> = self.noted.added().into_iter().collect();
        for c in self.unheld.removed().into_iter().chain(self.unpending.removed()) {
            out.extend(engine.commit_blobs(&c).local()?.iter().copied());
        }
        Ok(out)
    }
}

/// What an awaited value opens with: its read secrets, and whether they open whole (a thing's
/// sections open whole only while this node holds it, `Engine::section_keys`; S's entries
/// while S's thing is held whole, `Engine::held_whole`).
/// What opens a parked entry: whether S's thing is held whole, the read secrets, and the claim
/// keys (public halves) its blocks may hold a claim to (spec/sync-store.md §3 Taking a claim).
type Keys = (bool, Vec<osis_crypto::Secret32>, Vec<[u8; 32]>);

/// A read secret an entry waits for: one of S's (`Engine::opening_secrets`: its wrap opened
/// to nothing held or pending here), or one of a thing's (`Engine::section_keys`: a section of
/// its held commit's blob holding a missing part on that thing did not open, for want of a
/// secret or because this node does not hold the thing, spec/sync-judgement.md §1 Sealed
/// sections).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Awaits {
    Sync(Unit),
    Thing(Tid),
}

/// The parked entries by what they await, and what each awaits. `Sync(S)` is followed while S
/// is read; `Thing(t)` while an entry awaits it.
#[derive(Clone, Default)]
struct Parked {
    under: BTreeMap<Awaits, BTreeSet<(Unit, BlobId)>>,
    of: BTreeMap<(Unit, BlobId), BTreeSet<Awaits>>,
}

impl Parked {
    /// Parks entry `b` of S under `now`, unparked from whatever else it awaited. Whether it is
    /// parked under a value it was not.
    fn set(&mut self, creds: &mut Effects<Awaits, Keys>, s: Unit, b: BlobId, now: BTreeSet<Awaits>) -> bool {
        let was = match now.is_empty() {
            true => self.of.remove(&(s, b)).unwrap_or_default(),
            false => self.of.insert((s, b), now.clone()).unwrap_or_default(),
        };
        for a in was.difference(&now) {
            if let Some(xs) = self.under.get_mut(a) {
                xs.remove(&(s, b));
                if xs.is_empty() {
                    self.under.remove(a);
                    if matches!(a, Awaits::Thing(_)) {
                        creds.unwant(a);
                    }
                }
            }
        }
        let mut came = false;
        for a in now.difference(&was) {
            came = true;
            self.under.entry(*a).or_default().insert((s, b));
            if matches!(a, Awaits::Thing(_)) {
                creds.want(*a);
            }
        }
        came
    }

    /// Every entry of S unparked (S read no more).
    fn forget(&mut self, creds: &mut Effects<Awaits, Keys>, s: Unit) {
        let lo = (s, BlobId([0; 32]));
        let keys: Vec<(Unit, BlobId)> = self.of.range(lo..).take_while(|(k, _)| k.0 == s).map(|(k, _)| *k).collect();
        for (s, b) in keys {
            self.set(creds, s, b, BTreeSet::new());
        }
    }
}

/// The entries carrying a commit that pends here (spec/commits.md §4 Pending storage): the
/// engine keeps its pending copy only while an entry of it is in the store. A blob no entry names
/// any more lets its commit's pending entry carrier go once no blob of it is named (`release`).
/// Nothing kept but the feeds' cursors: a start sweeps every pending commit once.
#[derive(Clone, Default)]
struct Carriers {
    unnamed: Option<Feed<BlobId>>,
    /// Commits wanted redelivered (`Engine::redeliver_feed`).
    redeliver: Option<Feed<CommitId>>,
}

/// Blob `b`'s bytes held here: made again by the engine where it keeps the blob's seal
/// (`Engine::regenerate`, notes/engine-store.md, Blob seals), else as the store keeps them. The one way sync
/// reads a blob's bytes.
pub fn blob_bytes(engine: &mut Engine, store: &Store, b: &BlobId) -> Result<Option<Vec<u8>>> {
    if let Some(v) = engine.regenerate(b).local()? {
        return Ok(Some(v));
    }
    store.kept_bytes(b)
}

/// The bytes of the claim pages held here that blob `bytes` names (spec/wire.md §5 Claim pages):
/// what taking a claim of it reads beside it. None for a blob of no paged block.
pub fn page_bytes(engine: &mut Engine, store: &Store, bytes: &[u8]) -> Result<Vec<Vec<u8>>> {
    let Ok(Some(prefix)) = osis_blob::clear_prefix(bytes) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for p in prefix.blocks().iter().flat_map(|b| b.pages()) {
        out.extend(blob_bytes(engine, store, p)?);
    }
    Ok(out)
}

/// `Engine::open_entry` of entry `b` of read S. The one way sync opens an entry. Its bytes are
/// a peer's: a refusal (no store failure) leaves it unopened, opened again as a parked entry is.
pub(crate) fn open_entry(engine: &mut Engine, store: &Store, s: &Unit, b: &BlobId, wrap: &crate::types::Wrap, bytes: &[u8]) -> Result<Opened> {
    let pages = page_bytes(engine, store, bytes)?;
    Ok(engine.open_entry(s, b, wrap, bytes, &pages).isolate()?.unwrap_or(Opened::NotOpen))
}

/// `open_entry` of held entry `b` of S opened again: one opening bad now (a blob opened before
/// its header lists resolved, its prefix then refused; a part checked once its record came) is no
/// blob of its commit and is not kept (spec/commits.md §4; spec/sync-judgement.md §4 Own store),
/// as a pulled one opening bad never is: it leaves the store with no tombstone.
fn open_held(engine: &mut Engine, store: &mut Store, s: &Unit, b: &BlobId, wrap: &crate::types::Wrap, bytes: &[u8]) -> Result<Opened> {
    let o = open_entry(engine, store, s, b, wrap, bytes)?;
    if matches!(o, Opened::Bad) {
        store.unlog_entry(s, b)?;
    }
    Ok(o)
}

/// Whether an open of entry `b` left its commit pending here, or a record it carries loose: the
/// entry is kept as its carrier.
pub(crate) fn pends(engine: &mut Engine, b: &BlobId, o: &Opened) -> bool {
    match o {
        Opened::Commit(c, _) => engine.pends(c),
        Opened::Records(_) => engine.carries_loose(b),
        _ => false,
    }
}

/// Commit `c`'s entry carrier goes when no entry in the store names a blob of it, pending or
/// applied (spec/commits.md §4 Pending storage: kept only while something carries it;
/// `Engine::release_entry`, whose other carriers, reports, the engine follows itself).
pub(crate) fn release(engine: &mut Engine, store: &Store, c: &CommitId) -> Result<()> {
    if !engine.entry_carried(c) {
        return Ok(());
    }
    for b in engine.commit_blobs(c).local()?.iter() {
        if store.named(b)? {
            return Ok(());
        }
    }
    engine.release_entry(c).local()?;
    Ok(())
}

impl Carriers {
    fn settle(&mut self, engine: &mut Engine, store: &mut Store) -> Result<bool> {
        let mut acted = false;
        match self.unnamed.as_mut() {
            Some(f) => {
                for b in f.added() {
                    engine.forget_carrier(&b);
                    // its commit read first: an unnamed copy's row goes with it
                    let c = engine.blob_commit(&b);
                    if !store.named(&b)? {
                        engine.unnamed_blob(&b, !store.tombstoned_under(&b)?.is_empty()).local()?;
                    }
                    if let Some(c) = c {
                        release(engine, store, &c)?;
                    }
                }
            }
            None => {
                self.unnamed = Some(store.unnamed_feed());
                for c in engine.entry_carried_all() {
                    release(engine, store, &c)?;
                }
            }
        }
        // a commit wanted redelivered (a kept copy proved junk, spec/commits.md §4 Copies: the
        // node judges again the copies of the commit it holds as blobs): every entry naming a
        // blob of it opens again. It stays wanted until then, so a failure here reads every one
        // wanted again
        let wanted: Vec<CommitId> = match self.redeliver.as_mut() {
            Some(f) => f.added(),
            None => {
                self.redeliver = Some(engine.redeliver_feed());
                engine.redeliver_wanted().into_iter().map(|x| x.0).collect()
            }
        };
        for c in wanted {
            let Some(n) = engine.redeliver_naming(&c) else { continue };
            match reopen(engine, store, &c).and_then(|a| engine.redelivered(&c, n).local().map(|()| a)) {
                Ok(a) => acted |= a,
                Err(e) => {
                    self.redeliver = None;
                    return Err(e);
                }
            }
        }
        Ok(acted)
    }
}

impl Default for Follow {
    fn default() -> Follow {
        let mut caps = Effects::new("store: caps");
        caps.want(());
        Follow { set: SyncsFollow::default(), caps, heads: Effects::new("store: heads"), creds: Effects::new("store: read secrets"), parks: Effects::new("store: parks"), parked: Parked::default(), entries: None, unnamed: None, anew: None, read: BTreeSet::new(), carriers: Carriers::default() }
    }
}

impl std::fmt::Debug for Follow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Follow").field("set", &self.set).finish_non_exhaustive()
    }
}

impl Follow {
    /// Follows what moved, then the store's own time (`Store::settle_at`): whether anything
    /// acted.
    pub fn settle(&mut self, engine: &mut Engine, store: &mut Store, now: Time) -> Result<bool> {
        // entries added or gone since: followed or not before any read secret is looked at,
        // so a secret that came after an entry failed to open finds it parked
        let mut woken = Vec::new();
        match self.entries.as_mut() {
            Some(f) => {
                for (s, b) in f.added() {
                    match self.read.contains(&s) && store.entry(&s, &b)?.is_some() {
                        true => self.parks.want((s, b)),
                        false => unfollow(&mut self.parks, &mut self.parked, &mut self.creds, s, b),
                    }
                    // a claim page come after its blob: the blob, parked, may open by it now
                    // (spec/wire.md §5 Claim pages)
                    woken.extend(store.page_owner(&s, &b)?.map(|o| (s, o)));
                }
            }
            None => self.entries = Some(store.entry_feed()),
        }
        // a blob row no entry names keeps no note (`Engine::unnamed_blob`)
        match self.unnamed.as_mut() {
            Some(u) => {
                for b in u.moved(engine)? {
                    if !store.named(&b)? {
                        engine.unnamed_blob(&b, !store.tombstoned_under(&b)?.is_empty()).local()?;
                    }
                }
            }
            None => self.unnamed = Some(Unnamed::new(engine)),
        }
        let moved = self.set.settle(store);
        let mut acted = !moved.is_empty();
        for (s, was, now) in &moved {
            // every holder serves its head, a node keeping S in a blind store too (spec/sync-store.md §3)
            if was.is_some() {
                self.heads.unwant(&(*s, s.tid));
            }
            if now.is_some() {
                self.heads.want((*s, s.tid));
            }
            if self.read.remove(s) {
                self.creds.unwant(&Awaits::Sync(*s));
                for e in store.entries(s)? {
                    unfollow(&mut self.parks, &mut self.parked, &mut self.creds, *s, e.blob);
                }
                self.parked.forget(&mut self.creds, *s);
                // read no more: its complete passes and record blobs go with it (a pass of it
                // again when read again)
                if !now.is_some_and(|h| h.opens()) {
                    engine.forget_read(s).local()?;
                }
            }
            if now.is_some_and(|h| h.opens()) {
                self.read.insert(*s);
                self.creds.want(Awaits::Sync(*s));
            }
        }
        // S read from now on (a start, a grant, raised from kept in a blind store): its entries are
        // followed, and its read secrets' first settle opens those parked (spec/sync-judgement.md
        // §6 Read and unread move: raised to read opens what is held)
        for (s, _, now) in &moved {
            if now.is_some_and(|h| h.opens()) {
                for e in store.entries(s)? {
                    self.parks.want((*s, e.blob));
                }
            }
        }
        self.settle_parks(engine, store)?;
        woken.retain(|k| self.parked.of.contains_key(k));
        if !woken.is_empty() {
            acted |= open_these(engine, store, woken)?;
        }
        if !self.caps.due().is_empty()
            && let Some((_, c)) = self.caps.try_settle(&(), || engine.caps().local())?
        {
            store.set_caps(&c);
            acted = true;
        }
        for (s, t) in self.heads.due() {
            // a head this node judges no more (a hint: no current sync secret held) leaves the
            // store's as it stands; one blocked whole (no epoch covering every departure known)
            // is served, naming no key (spec/sync-store.md §3 Head)
            let r = self.heads.try_settle(&(s, t), || Ok::<_, crate::types::Error>(engine.unit_head(&t).local()?.filter(|o| o.established).map(|o| o.head.clone())))?;
            if let Some((_, Some(h))) = r {
                store.serve_head(&s, &h)?;
                acted = true;
            }
        }
        match self.anew.as_mut() {
            Some(f) => {
                for s in f.added() {
                    if self.read.contains(&s) {
                        acted |= open_parked_of(engine, store, &self.parked, s)?;
                    }
                }
            }
            None => {
                let (f, r) = store.anew_feed();
                r?;
                self.anew = Some(f);
            }
        }
        // a parked entry is opened as read secrets arrive (spec/sync-streams.md §4 Fill order;
        // S's first settle tries each once; a thing's, once it names a secret)
        // an entry of S whose commit is neither held nor pending, thrown out while S's thing was
        // not held whole (spec/commits.md §4 Outside the node closure: before its
        // keysets arrive), opens again as one comes to be: no pull brings a blob held
        let read = &self.read;
        for a in self.creds.due() {
            let r = self.creds.try_settle(&a, || match a {
                Awaits::Sync(s) => {
                    let whole = read.contains(&s) && engine.held_whole(&s.tid);
                    let claims = engine.read_credentials(&s).local()?.map(|c| c.claim_keys.iter().map(|(_, _, k)| k.verifying_key().to_bytes()).collect()).unwrap_or_default();
                    engine.opening_secrets(&s).map(|v| (whole, v, claims)).local()
                }
                Awaits::Thing(t) => Ok(engine.section_keys(&t)).map(|(w, v)| (w, v, Vec::new())),
            })?;
            let Some((was, now)) = r else { continue };
            let was = match (was, a) {
                (None, Awaits::Thing(_)) => Some((false, Vec::new(), Vec::new())),
                (w, _) => w,
            };
            // opened again by a secret or a claim key it did not have, or as its thing comes to
            // be held
            let (whole, keys, claims) = &now;
            if was.is_some_and(|(ww, w, wc)| (ww || !whole || keys.is_empty() && claims.is_empty()) && keys.iter().all(|e| w.contains(e)) && claims.iter().all(|c| wc.contains(c))) {
                continue;
            }
            acted |= open_parked(engine, store, &self.parked, &a)?;
        }
        // what the opens moved (a commit taken, a blob held or noted) parks its entries anew
        acted |= self.settle_parks(engine, store)?;
        // a blob a waiting commit came to want that the store holds already (taken unopened
        // before any walk named it: a chunk fetched ahead of the node above it) is handed over,
        // as one arriving wanted is (`Engine::open_entry`); what the walk wants next comes at
        // the next settle
        let mut wanted = Vec::new();
        for b in engine.take_wanted() {
            if let Some(bytes) = blob_bytes(engine, store, &b)? {
                wanted.push((b, bytes));
            }
        }
        if !wanted.is_empty() {
            engine.put_blobs(wanted).local()?;
            acted = true;
        }
        acted |= self.carriers.settle(engine, store)?;
        acted |= store.settle_at(now)?;
        Ok(acted)
    }
}

impl Follow {
    /// Tests: the entries of S parked under S's read secrets.
    pub fn parked_for(&self, s: &Unit) -> Vec<BlobId> {
        self.parked.under.get(&Awaits::Sync(*s)).into_iter().flatten().map(|k| k.1).collect()
    }

    /// Brings `parked` to `parks`' verdicts on what moved. Whether an entry was parked anew.
    fn settle_parks(&mut self, engine: &mut Engine, store: &Store) -> Result<bool> {
        let mut moved = false;
        for (s, b) in self.parks.due() {
            let Some((_, now)) = self.parks.try_settle(&(s, b), || awaits(engine, store, &s, &b))? else { continue };
            moved |= self.parked.set(&mut self.creds, s, b, now);
        }
        Ok(moved)
    }
}

/// Entry `b` of S followed no more (gone, or S read no more): unparked.
fn unfollow(parks: &mut Effects<(Unit, BlobId), BTreeSet<Awaits>>, parked: &mut Parked, creds: &mut Effects<Awaits, Keys>, s: Unit, b: BlobId) {
    parks.unwant(&(s, b));
    parked.set(creds, s, b, BTreeSet::new());
}

/// Opens again every entry in the store naming a blob of commit `c` (`Engine::redeliver_feed`).
/// Whether one opened.
fn reopen(engine: &mut Engine, store: &mut Store, c: &CommitId) -> Result<bool> {
    let mut opened = false;
    for b in engine.commit_blobs(c).local()?.iter() {
        let Some(bytes) = blob_bytes(engine, store, b)? else { continue };
        for s in store.naming(b)? {
            let Some(e) = store.entry(&s, b)? else { continue };
            open_held(engine, store, &s, b, &e.wrap, &bytes)?;
            opened = true;
        }
    }
    Ok(opened)
}

/// What entry `b` of S waits for, a verdict over stamped reads (`Follow::parks`): S's read
/// secrets when its commit is neither held nor pending here (it did not open, what it opened to
/// was thrown out, or, an own log, the commit was forgotten with lost access and opens again
/// when access returns); the read secrets of each thing a section of its blob did not open on,
/// held from another blob or not (one held may be dropped later with no move of the entry:
/// `Engine::blob_awaits_secrets`; a sibling's account rotation, its seed under a D epoch
/// established only once the rotation's header and list count; a commit held from a
/// certificate copy, the rest of which opens once its thing's secrets arrive). A blob naming no
/// commit waits for S's read secrets until it opens to something: records, noted under S
/// (`Engine::cert_blob_noted`), or a blob a waiting commit links, held by the engine
/// (`Engine::holds_blob`). An own entry naming no commit (a certificate blob sealed here from
/// what is held) waits for nothing, as does an entry gone.
fn awaits(engine: &mut Engine, store: &Store, s: &Unit, b: &BlobId) -> Result<BTreeSet<Awaits>> {
    osis_base::costs::count("store: parks judged", 1);
    let Some(e) = store.entry(s, b)? else { return Ok(BTreeSet::new()) };
    Ok(match engine.blob_commit(b) {
        Some(c) => {
            let mut a: BTreeSet<Awaits> = engine.blob_awaits_secrets(b).into_iter().map(Awaits::Thing).collect();
            if !engine.holds_commit(&c) && !engine.pends(&c) {
                a.insert(Awaits::Sync(*s));
            }
            a
        }
        None if e.own || engine.cert_blob_noted(s, b) || engine.holds_blob(b).local()? => BTreeSet::new(),
        None => BTreeSet::from([Awaits::Sync(*s)]),
    })
}

/// Opens the entries parked under `a`, the only ones its read secrets may open; each is parked
/// again under what it still waits for by `Follow::parks`, as what it opened to moves its
/// verdict. Whether one opened. O(the entries parked under `a`), never S's entries.
fn open_parked(engine: &mut Engine, store: &mut Store, parked: &Parked, a: &Awaits) -> Result<bool> {
    let xs: Vec<(Unit, BlobId)> = parked.under.get(a).map(|x| x.iter().copied().collect()).unwrap_or_default();
    open_these(engine, store, xs)
}

/// Opens again every parked entry of S, whatever it awaits (S pulled anew, spec/sync-judgement.md
/// §4 Dropped bodies: a strong newly reaching a thing whose record is not held, so a held blob's
/// section of it may give the record now, §1 Sealed sections).
fn open_parked_of(engine: &mut Engine, store: &mut Store, parked: &Parked, s: Unit) -> Result<bool> {
    let lo = (s, BlobId([0; 32]));
    let xs: Vec<(Unit, BlobId)> = parked.of.range(lo..).take_while(|(k, _)| k.0 == s).map(|(k, _)| *k).collect();
    open_these(engine, store, xs)
}

fn open_these(engine: &mut Engine, store: &mut Store, xs: Vec<(Unit, BlobId)>) -> Result<bool> {
    let mut opened = false;
    osis_base::costs::count("store: parked examined", xs.len() as u64);
    for (s, b) in xs {
        let Some(e) = store.entry(&s, &b)? else { continue };
        let Some(bytes) = blob_bytes(engine, store, &b)? else { continue };
        let o = open_held(engine, store, &s, &b, &e.wrap, &bytes)?;
        if pends(engine, &b, &o) {
            continue;
        }
        if matches!(o, Opened::Commit(..) | Opened::Linked | Opened::Records(_)) {
            opened = true;
        }
    }
    Ok(opened)
}
