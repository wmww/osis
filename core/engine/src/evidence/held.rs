//! The derivation's input from the engine's held set (notes/evidence-derivation.md, The engine's
//! input): per held copy (commit, thing) its parts on that thing, and the record
//! edges. Read from the index and the held `sync.0` bodies; nothing is kept.
//!
//! `Engine::check_evidence` is the engine side of the joint property (spec/permissions.md §4;
//! held-model `World::joint`), tests only: per thing, a reader holding the thing's bodies plus
//! exactly the copies the derivation requires judges each of those bodies under osis-perm `paths`
//! as the node holding everything does.

use super::{CopyId, Del, Evidence, Kind, Level, Part, Places, Write};
use crate::engine::{Core, Tx};
use crate::error::Result;
use osis_base::{CommitId, Holder, Tid};
use osis_perm::paths::{Commit, Paths, PartKind};
use osis_perm::WriteId;
use std::collections::{BTreeMap, BTreeSet};

/// A step ID or a delete key: 32 bytes.
pub type Key32 = [u8; 32];
/// The derivation over the engine's held set: its holders things or keys (a key hop's grant
/// writes, `signers.0`'s, are evidence as any grant's).
pub type Ev = Evidence<CommitId, Tid, Key32, Holder>;
/// The held copies with their parts as the derivation takes them.
pub type Copies = super::HeldCopies<CommitId, Tid, Key32, Holder>;
/// One commit's copies, by thing.
pub(crate) type CopyParts = BTreeMap<Tid, Vec<Part<Tid, Key32, Holder>>>;

impl super::Holds<Tid> for Holder {
    fn thing(&self) -> Option<Tid> {
        Holder::thing(self)
    }
}

/// Things to their records' holders (mint admin or key), of every held creation record: the walk's
/// records.
fn records(core: &Core) -> BTreeMap<Tid, Holder> {
    let held = &core.ix.held;
    held.things().filter_map(|t| Some((*t, held.created(t)?.holder()))).collect()
}

/// Every held copy with its parts (`copy_parts` of each held commit).
pub(crate) fn copies(tx: &mut Tx<'_>) -> Result<Copies> {
    let ids: Vec<CommitId> = tx.core.ix.commits.keys().copied().collect();
    let mut out = Copies::new();
    for id in ids {
        for (t, ps) in copy_parts(tx, &id)? {
            out.insert((id, t), ps);
        }
    }
    Ok(out)
}

/// Held commit `id`'s copies, per thing its parts there: per aspect on the thing a part (a
/// `roles.0` aspect: one per grant write it makes there, else one with no grant write), per purge
/// item on it a content part. Hops from the path the commit states for the thing (`None` while a
/// split entry has not opened here); delete keys at levels 1 and 3 for each thing up the part's
/// thing's record chain (the one whose keysets bear a key places it, spec/crypto.md §7 Checked
/// keys; the others place nothing); placed keys from a held `keys.0` body, snapshots included. It reads the commit's header and view, its
/// role commit reading, the records up its things' chains and its held `keys.0` body: what a
/// derivation fed per commit follows.
pub(crate) fn copy_parts(tx: &mut Tx<'_>, id: &CommitId) -> Result<CopyParts> {
    let id = *id;
    let Some(m) = tx.core.ix.commits.get(&id).cloned() else { return Ok(BTreeMap::new()) };
    let h = m.header.clone();
    let mut parts: BTreeMap<Tid, Vec<Part<Tid, Key32, Holder>>> = BTreeMap::new();
    let mut places_at: Vec<(Tid, usize, usize)> = Vec::new();
    {
        let core: &Core = tx.core;
        let rc = core.ix.held.grant_commit(&id).cloned();
        // the mint admins a path's shape reads: up the chains of the signer, the path's members
        // and the thing written
        let minted = |ts: &mut dyn Iterator<Item = Tid>| -> BTreeMap<Tid, Holder> {
            let mut out = BTreeMap::new();
            for t in ts {
                let mut x = t;
                while let Some(a) = core.ix.held.created(&x).map(|r| r.holder()) {
                    if out.insert(x, a).is_some() {
                        break;
                    }
                    let Holder::Thing(a) = a else { break };
                    x = a;
                }
            }
            out
        };
        let key = crate::apply::validity::signing_key(core, &m.view);
        let hops = |t: &Tid, grant_class: bool| -> Option<Vec<(Holder, Tid)>> {
            let (along, direct, _) = crate::apply::validity::stated(&h, &m.view, t)?;
            let mint = minted(&mut along.iter().copied().chain([h.signer, *t]));
            Some(osis_perm::paths::hops(&mint, key, h.signer, &along, direct, *t, None, grant_class))
        };
        for (ai, a) in h.aspects.iter().enumerate() {
            let t = a.tid;
            let bases: Vec<Tid> = core.record_chain(&t).filter_map(|s| s.thing()).collect();
            let dels: Vec<Del<Tid, Key32>> = a
                .keys
                .iter()
                .filter_map(|k| h.keys.get(*k))
                .filter_map(|k| Some((level(k.level)?, k.key)))
                .flat_map(|(level, key)| bases.iter().map(move |base| Del { base: *base, level, key }))
                .collect();
            let on = parts.entry(t).or_default();
            // a grant aspect's parts: one per grant write there, things' on `roles.0`, keys' on
            // `signers.0`
            let writes: Vec<(usize, &osis_perm::GrantOp)> = match (&rc, crate::apply::validity::Grants::of(a.ak.as_str())) {
                (Some(rc), Some(g)) => rc.ops.iter().enumerate().filter(|(_, o)| o.target == t && crate::apply::validity::Grants::of_holder(&o.holder) == g).collect(),
                _ => Vec::new(),
            };
            if let (Some(rc), false) = (&rc, writes.is_empty()) {
                for (_, o) in writes {
                    let path = rc.path_to(&t);
                    let kind = Kind::Write(Write { holder: o.holder });
                    let mint = minted(&mut path.iter().copied().chain([rc.signer, t]));
                    let hops = osis_perm::paths::hops(&mint, rc.key, rc.signer, path, rc.direct, t, Some(o.holder), true);
                    on.push(Part { kind, hops: Some(hops), dels: dels.clone(), places: vec![] });
                }
                continue;
            }
            if a.ak.as_str() == "keys.0" {
                places_at.push((t, on.len(), ai));
            }
            on.push(Part { kind: Kind::Content, hops: hops(&t, false), dels, places: vec![] });
        }
        for item in &h.purge {
            let (t, _, _) = crate::retention::purge::item_names(item);
            parts.entry(*t).or_default().push(Part::new(Kind::Content, hops(t, false)));
        }
    }
    for (t, i, ai) in places_at {
        let places = placed_keys(tx, &id, ai)?;
        if let Some(p) = parts.get_mut(&t).and_then(|v| v.get_mut(i)) {
            p.places = places;
        }
    }
    Ok(parts)
}

fn level(l: u8) -> Option<Level> {
    match l {
        1 => Some(Level::Admin),
        3 => Some(Level::Writer),
        _ => None,
    }
}

/// The keys the held `keys.0` body of commit `id` (aspect `ai`) places (spec/crypto.md §7 Checked
/// keys): its admin keyset's delete key, its write keyset's write key. None where the body is not
/// held.
fn placed_keys(tx: &mut Tx<'_>, id: &CommitId, ai: usize) -> Result<Vec<Places<Key32>>> {
    let Some(f) = crate::apply::held_fragment(tx, id, ai)? else { return Ok(vec![]) };
    let w = crate::apply::keys::keys_write(&f);
    let at = |r: osis_base::Role, level| w.keysets.get(&r).and_then(|k| k.key.as_ref()).and_then(crate::apply::keys::signing_key_bytes).map(|key| Places { level, key });
    Ok([at(osis_base::Role::Admin, Level::Admin), at(osis_base::Role::Write, Level::Writer)].into_iter().flatten().collect())
}

/// The derivation over `copies`, with units `sids` (unit, its unit's things).
pub fn derive(copies: &Copies, sids: &[(Tid, Vec<Tid>)]) -> Ev {
    let mut ev = Ev::new();
    for (s, unit) in sids {
        ev.add_sid(*s);
        for t in unit {
            ev.join(s, *t);
        }
    }
    for (c, ps) in copies {
        ev.add(*c, ps.clone());
    }
    ev
}

impl crate::Engine {
    /// The held copies as the evidence derivation takes them (tests).
    #[doc(hidden)]
    pub fn evidence_copies(&mut self) -> Result<Copies> {
        osis_base::costs::paused(|| osis_perm::uncounted(|| osis_base::memo::unrecorded(|| self.read(copies))))
    }

    /// The keys the held `keys.0` body of commit `id`'s aspect `ai` places (tests).
    #[doc(hidden)]
    pub fn placed_keys(&mut self, id: &CommitId, ai: usize) -> Result<Vec<Places<Key32>>> {
        let id = *id;
        osis_base::costs::paused(|| osis_perm::uncounted(|| osis_base::memo::unrecorded(|| self.read(|tx| placed_keys(tx, &id, ai)))))
    }

    /// The derivation over the held set with units `sids` (tests).
    #[doc(hidden)]
    pub fn evidence(&mut self, sids: &[(Tid, Vec<Tid>)]) -> Result<Ev> {
        let copies = self.evidence_copies()?;
        Ok(derive(&copies, sids))
    }

    /// The work the kept derivation (`evidence::kept`) has done, brought up to date, and the
    /// commits whose copies it has read (tests).
    #[doc(hidden)]
    pub fn evidence_counts(&mut self) -> Result<(super::Counts, u64)> {
        let counts = self.kept_evidence()?.counts();
        Ok((counts, self.core.evidence.read))
    }

    /// The read things whose certificates the follow has derived so far (`sync::certified`),
    /// brought up to date (tests).
    #[doc(hidden)]
    pub fn certificates_derived(&mut self) -> Result<u64> {
        self.follow_certificates()?;
        Ok(self.core.certified.derived)
    }

    /// The engine side of the joint property (tests): per thing `t` with a held part, as the
    /// unit of a unit holding `t` alone, the derivation built with the copies taken in two
    /// orders agrees with itself and from scratch; and a reader holding `t`'s bodies plus exactly
    /// the copies it requires judges each body on `t` (content validity, grant write status) under
    /// osis-perm `paths` as the node holding everything does; and the derivation the engine keeps
    /// fed per commit (`evidence::kept`) is the one derived from nothing. `Some`: the first
    /// difference.
    #[doc(hidden)]
    pub fn check_evidence(&mut self) -> Result<Option<String>> {
        let kept = self.kept_evidence()?;
        if let Some(d) = osis_base::costs::paused(|| self.kept_differs(&kept))? {
            return Ok(Some(format!("kept against from scratch: {d}")));
        }
        if let Some(d) = self.check_certified()? {
            return Ok(Some(format!("followed certificates against derived anew: {d}")));
        }
        let copies = self.evidence_copies()?;
        let walk: Vec<Commit> = {
            let core = &self.core;
            core.ix.commits.keys().filter_map(|id| crate::apply::validity::reading(core, id)).map(|h| h.commit()).collect()
        };
        let things: BTreeSet<Tid> = copies.keys().map(|c| c.1).collect();
        let sids: Vec<(Tid, Vec<Tid>)> = things.iter().map(|t| (*t, vec![*t])).collect();
        let ev = derive(&copies, &sids);
        if let Err(e) = ev.check() {
            return Ok(Some(format!("incremental against from scratch: {e}")));
        }
        // the copies in the reverse order, the units after
        let mut back = Ev::new();
        for (c, ps) in copies.iter().rev() {
            back.add(*c, ps.clone());
        }
        for (s, unit) in &sids {
            back.add_sid(*s);
            for t in unit {
                back.join(s, *t);
            }
        }
        let recs = records(&self.core);
        let full = Paths::evaluate(&recs, BTreeSet::new(), &walk);
        for t in &things {
            let req: BTreeSet<CopyId<CommitId, Tid>> = ev.required(t).map(|r| r.keys().copied().collect()).unwrap_or_default();
            let req_back: BTreeSet<CopyId<CommitId, Tid>> = back.required(t).map(|r| r.keys().copied().collect()).unwrap_or_default();
            if req != req_back {
                return Ok(Some(format!("{t:?}: copies taken in reverse order give {req_back:?}, in order {req:?}")));
            }
            let (held, ids) = reader_set(&walk, t, &req);
            let reader = Paths::evaluate(&recs, BTreeSet::new(), &held);
            for c in &walk {
                for (i, p) in c.parts.iter().enumerate().filter(|(_, p)| p.on == *t) {
                    let w = WriteId(c.id, i as u32);
                    let r = ids.get(&w).copied().unwrap_or(w);
                    let (a, b) = match p.kind {
                        PartKind::Delta(_) => (format!("{:?}", full.content(&w)), format!("{:?}", reader.content(&r))),
                        PartKind::Grant(_) => (format!("{:?}", full.status(&w)), format!("{:?}", reader.status(&r))),
                        PartKind::None => continue,
                    };
                    if a != b {
                        return Ok(Some(format!("{t:?}: part {w:?} judged {a} holding everything, {b} holding the bodies and the required copies {req:?}")));
                    }
                }
            }
        }
        Ok(None)
    }
}

/// A reader's held commits: every part on `t` and each part on a required copy's thing, with each
/// kept part's index in its full commit.
fn reader_set(walk: &[Commit], t: &Tid, req: &BTreeSet<CopyId<CommitId, Tid>>) -> (Vec<Commit>, BTreeMap<WriteId, WriteId>) {
    let mut out = Vec::new();
    let mut ids = BTreeMap::new();
    for c in walk {
        let keep: Vec<usize> = (0..c.parts.len()).filter(|&i| c.parts.get(i).is_some_and(|p| p.on == *t || req.contains(&(c.id, p.on)))).collect();
        if keep.is_empty() {
            continue;
        }
        for (n, &i) in keep.iter().enumerate() {
            ids.insert(WriteId(c.id, i as u32), WriteId(c.id, n as u32));
        }
        out.push(Commit { parts: keep.iter().filter_map(|&i| c.parts.get(i).cloned()).collect(), ..c.clone() });
    }
    (out, ids)
}
