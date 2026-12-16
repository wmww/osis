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
    /// The blobs waiting commits come to want (`Engine::wants_feed`).
    wants: Option<Feed<BlobId>>,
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

/// What opens a parked entry: whether its read secrets open whole (a thing's sections open
/// whole only while this node holds it, `Engine::section_keys`; S's always), the read secrets,
/// and the claim keys (public halves) its blocks may hold a claim to (spec/sync-store.md §3
/// Taking a claim).
type Keys = (bool, Vec<osis_crypto::Secret32>, Vec<[u8; 32]>);

/// A read secret an entry waits for: one of S's (`Engine::opening_secrets`: its blob opened
/// to no commit or records), or one of a thing's (`Engine::section_keys`: a section of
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

/// The entries carrying a commit here (spec/commits.md §4 Pending storage): the engine keeps a
/// pending copy only while carried, and an entry carrier stands while an entry in the store names
/// a blob of the commit or a source's stream serving its unit whole shows one (`stands`). A
/// verdict per commit an entry carries, judged again as what it reads moves (the commit's blobs,
/// their naming, their showing), so whatever order an entry and its blob row go in, the carrier
/// goes with the last of them. Nothing kept but the feeds' cursors and the verdicts.
#[derive(Clone)]
struct Carriers {
    unnamed: Option<Feed<BlobId>>,
    /// The engine's carrier rows, followed (`Engine::carrier_feeds`).
    carried: Option<(Feed<CommitId>, Removals<CommitId>)>,
    /// Per commit an entry carries, whether that carrier stands (`stands`).
    entries: Effects<CommitId, bool>,
    /// Commits wanted redelivered (`Engine::redeliver_feed`).
    redeliver: Option<Feed<CommitId>>,
    /// Per blob row no entry names, whether an entry names it again and whether a source's
    /// stream shows it (`Engine::unnamed_blob`): judged again as either moves, followed while
    /// only a showing keeps it.
    unnamed_rows: Effects<BlobId, (bool, bool)>,
}

impl Default for Carriers {
    fn default() -> Carriers {
        Carriers { unnamed: None, carried: None, entries: Effects::new("store: entry carriers"), redeliver: None, unnamed_rows: Effects::new("store: unnamed blob rows") }
    }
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

/// Whether commit `c`'s entry carrier stands: an entry in the store names a blob of it, or a
/// source's stream serving its unit whole shows one (`Store::shown_whole`). A showing carries it
/// so an entry of a commit still pending after a pass leaves (`read`) while what it awaits can
/// still bring it, and is not fetched again meanwhile: its blob rows stay as it pends, so the
/// want reads them known.
fn stands(engine: &mut Engine, store: &Store, c: &CommitId) -> Result<bool> {
    for b in engine.commit_blobs(c).local()?.iter() {
        if store.named(b)? || store.shown_whole(b)? {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Carriers {
    /// Each blob row no entry names whose fate may have moved (`unnamed_rows`): the engine told
    /// whether a source shows it. Whether one was told.
    fn unnamed(&mut self, engine: &mut Engine, store: &Store) -> Result<bool> {
        let mut acted = false;
        let fx = &mut self.unnamed_rows;
        for b in fx.due() {
            let Some((_, (named, shown))) = fx.try_settle(&b, || {
                let named = store.named(&b)?;
                Ok::<_, crate::types::Error>((named, !named && store.shown_whole(&b)?))
            })?
            else {
                continue;
            };
            if !named {
                engine.unnamed_blob(&b, !store.tombstoned_under(&b)?.is_empty(), shown).local()?;
                acted = true;
            }
            if named || !shown || engine.blob_of(&b).is_none() {
                fx.unwant(&b);
            }
        }
        Ok(acted)
    }

    /// Each entry carrier whose verdict moved, brought into line: one that no longer stands goes
    /// (`Engine::release_entry`), and the blob rows of its commit are judged again (a row of a
    /// commit no longer pending goes with it). Whether one went.
    fn entries(&mut self, engine: &mut Engine, store: &Store) -> Result<bool> {
        match self.carried.as_mut() {
            Some((added, removed)) => {
                for c in added.added().into_iter().chain(removed.removed()) {
                    match engine.entry_carried(&c) {
                        true => self.entries.want(c),
                        false => self.entries.unwant(&c),
                    }
                }
            }
            None => {
                self.carried = Some(engine.carrier_feeds());
                for c in engine.entry_carried_all() {
                    self.entries.want(c);
                }
            }
        }
        let mut acted = false;
        for c in self.entries.due() {
            self.entries.try_settle(&c, || stands(engine, store, &c))?;
            if self.entries.value(&c) == Some(false) && engine.entry_carried(&c) {
                let blobs = engine.commit_blobs(&c).local()?;
                engine.release_entry(&c).local()?;
                for b in blobs.iter() {
                    self.unnamed_rows.want(*b);
                }
                self.entries.unwant(&c);
                acted = true;
            }
        }
        Ok(acted)
    }

    fn settle(&mut self, engine: &mut Engine, store: &mut Store) -> Result<bool> {
        let mut acted = false;
        match self.unnamed.as_mut() {
            Some(f) => {
                for b in f.added() {
                    engine.forget_carrier(&b);
                    self.unnamed_rows.want(b);
                }
            }
            None => {
                self.unnamed = Some(store.unnamed_feed());
                // a copy's row kept while shown: the showing may have gone while down
                for b in engine.copy_blobs() {
                    self.unnamed_rows.want(b);
                }
            }
        }
        acted |= self.entries(engine, store)?;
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
        Follow { set: SyncsFollow::default(), caps, heads: Effects::new("store: heads"), creds: Effects::new("store: read secrets"), parks: Effects::new("store: parks"), parked: Parked::default(), entries: None, unnamed: None, anew: None, read: BTreeSet::new(), carriers: Carriers::default(), wants: None }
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
                    self.carriers.unnamed_rows.want(b);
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
        for a in self.creds.due() {
            let r = self.creds.try_settle(&a, || match a {
                Awaits::Sync(s) => {
                    let claims = engine.read_credentials(&s).local()?.map(|c| c.claim_keys.iter().map(|(_, _, k)| k.verifying_key().to_bytes()).collect()).unwrap_or_default();
                    engine.opening_secrets(&s).map(|v| (true, v, claims)).local()
                }
                Awaits::Thing(t) => Ok(engine.section_keys(&t)).map(|(w, v)| (w, v, Vec::new())),
            })?;
            let Some((was, now)) = r else { continue };
            let was = match (was, a) {
                (None, Awaits::Thing(_)) => Some((false, Vec::new(), Vec::new())),
                (w, _) => w,
            };
            // opened again by a secret or a claim key it did not have, or as its thing comes to
            // be held whole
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
        let newly: Vec<BlobId> = match self.wants.as_mut() {
            Some(f) => f.added().into_iter().filter(|b| engine.wants_blob(b)).collect(),
            None => {
                self.wants = Some(engine.wants_feed());
                engine.blob_wants().local()?.missing.into_iter().collect()
            }
        };
        for b in newly {
            if let Some(bytes) = blob_bytes(engine, store, &b)? {
                wanted.push((b, bytes));
            }
        }
        if !wanted.is_empty() {
            engine.put_blobs(wanted).local()?;
            acted = true;
        }
        acted |= self.carriers.settle(engine, store)?;
        acted |= self.carriers.unnamed(engine, store)?;
        acted |= store.settle_at(now)?;
        Ok(acted)
    }
}

impl Follow {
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

/// What entry `b` of S waits for, a verdict over stamped reads (`Follow::parks`): the read
/// secrets of each thing a section of its blob did not open on,
/// held from another blob or not (one held may be dropped later with no move of the entry:
/// `Engine::blob_awaits_secrets`; a sibling's account rotation, its seed under a D epoch
/// established only once the rotation's header and list count; a commit held from a
/// certificate copy, the rest of which opens once its thing's secrets arrive). A blob naming no
/// commit waits for S's read secrets until it opens to records, noted under S
/// (`Engine::cert_blob_noted`), or is logged as an own entry (a certificate blob sealed here, a
/// piece taken): an own entry naming no commit waits for nothing, as does an entry gone. A
/// pulled piece not yet logged as own (S's first sync under way) is opened again as S's read
/// secrets move, at no other cost.
fn awaits(engine: &mut Engine, store: &Store, s: &Unit, b: &BlobId) -> Result<BTreeSet<Awaits>> {
    osis_base::costs::count("store: parks judged", 1);
    let Some(e) = store.entry(s, b)? else { return Ok(BTreeSet::new()) };
    Ok(match engine.blob_commit(b) {
        Some(_) => engine.blob_awaits_secrets(b).into_iter().map(Awaits::Thing).collect(),
        None if e.own || engine.cert_blob_noted(s, b) => BTreeSet::new(),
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
