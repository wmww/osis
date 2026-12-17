//! What the store follows (notes/sync-store.md): the units this node syncs (`SyncsFollow`) and the engine's
//! caps, each an `Effects` value, so a step costs what moved; the entries whose wrap opened by no key held,
//! opened again as a key of their unit's thing comes (`Shut`); and the entries carrying a commit that pends
//! here (`Carriers`). A section of an opened entry left shut is the engine's to ask for again
//! (`Engine::redeliver_feed`). And the stamps each thing's entries bear, which the engine carries the evidence of
//! (`Stamps`).

use super::Store;
use crate::types::FromEngine;
use crate::types::Unit;
use crate::set::SyncsFollow;
use crate::types::Result;
use osis_base::memo::{Effects, Feed, Removals, Stamped};
use osis_base::{BlobId, CommitId, KeyId, Time};
use osis_engine::Engine;
use osis_engine::sync::{Caps, Holding, Opened};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone)]
pub struct Follow {
    set: SyncsFollow,
    caps: Effects<(), Arc<Caps>>,
    /// Per unit whose entries are opened here, the keys of its thing its wraps are tried with.
    keys: Effects<Unit, BTreeSet<KeyId>>,
    shut: Shut,
    entries: Option<Feed<(Unit, BlobId)>>,
    /// The blob rows no entry names judged again as their commit leaves the held and pending
    /// sets, or as they are noted (`Engine::unnamed_blob`).
    unnamed: Option<Unnamed>,
    /// The units pulled anew (`Store::anew_feed`): a pull anew fetches what is not held, so
    /// what is held and parked opens again here (spec/sync-judgement.md §4 Dropped bodies: it
    /// opens again each entry its store still holds).
    anew: Option<Feed<Unit>>,
    carriers: Carriers,
    /// The blobs waiting commits come to want (`Engine::wants_feed`).
    wants: Option<Feed<BlobId>>,
    stamps: StampPaths,
}

/// A stamp's path, by how many entries bear it.
type Borne = (u32, Arc<osis_blob::Along>);

/// Per thing, the stamps the entries of its units bear, each with how many do: told to the engine as they come and
/// go (`Engine::set_stamped`), which carries what their paths rest on under those units
/// (spec/sync-judgement.md §2 Evidence).
#[derive(Clone)]
struct StampPaths {
    of: BTreeMap<(Unit, BlobId), [u8; 32]>,
    on: Stamped<osis_base::Tid, BTreeMap<[u8; 32], Borne>>,
    /// Per thing, the paths last told.
    told: Effects<osis_base::Tid, BTreeSet<[u8; 32]>>,
}

impl Default for StampPaths {
    fn default() -> StampPaths {
        StampPaths { of: BTreeMap::new(), on: Stamped::new("store: stamp paths"), told: Effects::new("store: stamp paths told") }
    }
}

impl StampPaths {
    /// Entry `b` of S bears `now`.
    fn note(&mut self, s: Unit, b: BlobId, now: Option<&osis_blob::Stamp>) {
        if s.kind == osis_blob::UnitKind::Log {
            return;
        }
        let id = now.map(|x| x.by.id());
        let was = match id {
            Some(id) => self.of.insert((s, b), id),
            None => self.of.remove(&(s, b)),
        };
        if was == id {
            return;
        }
        self.on.update(s.tid, |on| {
            let mut on = on.unwrap_or_default();
            if let Some(w) = was
                && let Some(x) = on.get_mut(&w)
            {
                x.0 -= 1;
                if x.0 == 0 {
                    on.remove(&w);
                }
            }
            if let (Some(id), Some(st)) = (id, now) {
                on.entry(id).or_insert_with(|| (0, st.by.clone())).0 += 1;
            }
            (!on.is_empty()).then_some(on)
        });
        self.told.want(s.tid);
    }

    /// S is held no more: its entries bear nothing here.
    fn gone(&mut self, s: &Unit) {
        let held: Vec<BlobId> = self.of.range((*s, BlobId([0; 32]))..=(*s, BlobId([0xff; 32]))).map(|x| x.0.1).collect();
        held.into_iter().for_each(|b| self.note(*s, b, None));
    }

    fn tell(&mut self, engine: &mut Engine) -> Result<bool> {
        let mut acted = false;
        for t in self.told.due() {
            let on = &self.on;
            let ids = || on.get(&t).map(|x| x.keys().copied().collect()).unwrap_or_default();
            if self.told.settle(&t, ids).is_none() {
                continue;
            }
            let by: Vec<Arc<osis_blob::Along>> = self.on.get(&t).into_iter().flat_map(|x| x.values()).map(|x| x.1.clone()).collect();
            if by.is_empty() {
                self.told.unwant(&t);
            }
            engine.set_stamped(&t, &by).local()?;
            acted = true;
        }
        Ok(acted)
    }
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

/// The entries of each unit opened here that no key held opened: opened again once a key of the unit's
/// thing comes, so one arriving before its key waits under that unit alone.
type Shut = BTreeMap<Unit, BTreeSet<BlobId>>;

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

/// `Engine::open_entry` of entry `b` of S, the one way sync opens an entry. Its bytes are a peer's: a
/// refusal (no store failure) leaves it shut.
pub(crate) fn open_entry(engine: &mut Engine, s: &Unit, wrap: &crate::types::Wrap, bytes: &[u8]) -> Result<Opened> {
    Ok(engine.open_entry(s, wrap, bytes).isolate()?.unwrap_or(Opened::Shut))
}

/// `open_entry` of held entry `b` of S opened again: one opening bad now (a blob opened before
/// its header lists resolved, its prefix then refused; a part checked once its record came) is no
/// blob of its commit and is not kept (spec/commits.md §4; spec/sync-judgement.md §4 Own store),
/// as a pulled one opening bad never is: it leaves the store with no tombstone.
fn open_held(engine: &mut Engine, store: &mut Store, s: &Unit, b: &BlobId, wrap: &crate::types::Wrap, bytes: &[u8]) -> Result<Opened> {
    let o = open_entry(engine, s, wrap, bytes)?;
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
                // a record blob dropped here and shown still is known while it is, so it is not fetched again
                if !shown {
                    engine.record_blob_gone(&b).local()?;
                }
                acted = true;
            }
            if named || !shown || engine.blob_of(&b).is_none() && engine.record_blob(&b).is_none() {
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
                    self.unnamed_rows.want(b);
                }
            }
            None => {
                self.unnamed = Some(store.unnamed_feed());
                // a copy's row kept while shown: the showing may have gone while down
                for b in engine.copy_blobs().into_iter().chain(engine.record_blobs().0) {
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
        Follow { set: SyncsFollow::default(), caps, keys: Effects::new("store: unit keys"), shut: Shut::new(), entries: None, unnamed: None, anew: None, carriers: Carriers::default(), wants: None, stamps: StampPaths::default() }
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
        // entries added or gone since, before any key is looked at: a key that came after an entry
        // failed to open finds it shut
        match self.entries.as_mut() {
            Some(f) => {
                for (s, b) in f.added() {
                    note(engine, store, &mut self.shut, s, b)?;
                    self.stamps.note(s, b, store.entry(&s, &b)?.and_then(|e| e.stamp).as_ref());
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
            if now.is_none() {
                self.keys.unwant(s);
                self.shut.remove(s);
                self.stamps.gone(s);
                // its complete passes go with it (a pass of it again when held again)
                engine.forget_pass(s).local()?;
            }
            if now.is_some() && was != now {
                // held from now on, or as another class: each entry that class opens and nothing opened yet is
                // opened (what one opened before may still bring is redelivery's)
                for e in store.entries(s)? {
                    note(engine, store, &mut self.shut, *s, e.blob)?;
                    self.stamps.note(*s, e.blob, e.stamp.as_ref());
                }
                self.keys.want(*s);
                acted |= open_shut(engine, store, &mut self.shut, s)?;
            }
        }
        if !self.caps.due().is_empty()
            && let Some((_, c)) = self.caps.try_settle(&(), || engine.caps().local())?
        {
            store.set_caps(&c);
            acted = true;
        }
        match self.anew.as_mut() {
            Some(f) => {
                for s in f.added() {
                    acted |= open_shut(engine, store, &mut self.shut, &s)?;
                }
            }
            None => {
                let (f, r) = store.anew_feed();
                r?;
                self.anew = Some(f);
            }
        }
        for s in self.keys.due() {
            let Some((was, now)) = self.keys.settle(&s, || engine.unit_keys(&s.tid)) else { continue };
            if !now.is_subset(&was.unwrap_or_default()) {
                acted |= open_shut(engine, store, &mut self.shut, &s)?;
            }
        }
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
        acted |= self.stamps.tell(engine)?;
        acted |= store.settle_at(now)?;
        Ok(acted)
    }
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

/// Entry `b` of S was added, changed or went: whether it waits for a key is noted in `shut`. A blob that
/// opened here is known (its commit, or the records it holds), an own one needs no opening, and one kept for a
/// blind store opens nothing but role entries.
fn note(engine: &mut Engine, store: &Store, shut: &mut Shut, s: Unit, b: BlobId) -> Result<()> {
    let waits = match (store.entry(&s, &b)?, store.holding(&s)) {
        (Some(e), Some(h)) => !e.own && (!matches!(h, Holding::Kept | Holding::Wanted) || e.role()) && engine.blob_commit(&b).is_none() && engine.record_blob(&b).is_none(),
        _ => false,
    };
    match waits {
        true => drop(shut.entry(s).or_default().insert(b)),
        false => {
            if let Some(bs) = shut.get_mut(&s) {
                bs.remove(&b);
            }
        }
    }
    Ok(())
}

/// Opens again each entry of S that is shut; those that still are stay.
fn open_shut(engine: &mut Engine, store: &mut Store, shut: &mut Shut, s: &Unit) -> Result<bool> {
    let bs = shut.remove(s).unwrap_or_default();
    osis_base::costs::count("store: shut entries tried", bs.len() as u64);
    let mut opened = false;
    for b in bs {
        let (Some(e), Some(bytes)) = (store.entry(s, &b)?, blob_bytes(engine, store, &b)?) else { continue };
        if store.holding(s) == Some(Holding::Kept) && !e.role() {
            continue;
        }
        match open_held(engine, store, s, &b, &e.wrap, &bytes)? {
            Opened::Shut => drop(shut.entry(*s).or_default().insert(b)),
            o => opened |= !pends(engine, &b, &o) && !matches!(o, Opened::Bad),
        }
    }
    Ok(opened)
}
