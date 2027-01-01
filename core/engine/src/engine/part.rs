//! What a node holds of one part of a commit (`Hold`), and which writes are a part's own (`Owned`).

use super::index;
use super::commits::View;
use osis_base::{ActorId, CommitId};
use osis_commit::{Form, Header};
use osis_crdt::{Dot, SourceKind};
use std::collections::BTreeSet;
use std::sync::Arc;

/// What a node holds of one part of an applied commit: one state, so no part is both dropped
/// and missing, or held as its leftover and dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Its body.
    Body,
    /// Its leftover: the body without the writes gone here (expired, purged: its own, or copies
    /// it carries; `retention::make_leftover`, `retention::strip_carried`), read from
    /// `records::LEFTOVER` as the body. Held for the engine, no body for node-sync
    /// (`Meta::body_gone`). `own_live`: none of its own writes gone (a snapshot, which has none,
    /// always while unexpired), held so only for the copies it lost; such a leftover is a body
    /// like a whole one for keep bounds, covering and a purge naming it. Else its own writes are
    /// gone and it is held for the copies it carries (`Meta::own_gone`; spec/history.md §8
    /// Dropping a body).
    Leftover { own_live: bool },
    /// Every delta of it dropped (as covered, expired or purged), with what it keeps.
    Dropped(Dropped),
    /// None of its deltas held here: a part that may still arrive late, or never, or one dropped
    /// under a cover since turned invalid (`retention::drops`) (spec/validity.md §2.4: a
    /// snapshot's copies of their writes count).
    Missing(Missing),
}

/// Why a part is missing, where it matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Missing {
    #[default]
    Plain,
    /// Reopened to be fetched again (`retention::drops`: valid again, uncovered, a
    /// fall), memory class: a memory commit holding no part stays known while one is
    /// (`retention::kept_invalid`), so a superseded part beside it does not take the commit, and
    /// the part to come, with it (`retention::memory::forget_if_spent`).
    ToFetch,
}

/// Why a part dropped, where that decides whether it can come back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropFor {
    /// For its bounds or expiry.
    #[default]
    Other,
    /// As covered (compaction, `Engine::drop_body`, with a coverer): it comes back as missing once
    /// no coverer carries it.
    Cover,
    /// While invalid, at the end of the transaction that judged it: it comes back as missing when
    /// it turns valid (`retention::drops`).
    Invalid,
    /// Its thing was destroyed (`retention::destroy`): as `Other`, but an own-gone leftover goes too.
    Destroyed,
    /// Every key a role commit's part on keys writes at is spent (spec/keys.md §9).
    Spent,
}

/// What a dropped part keeps in its commit record (spec/history.md §8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    /// The held valid snapshots that covered its body when it dropped (a forgotten one carries
    /// as the covers it dropped under do, `retention::handed`): their copies of its
    /// writes are its writes (`apply::rebuild`); once none carries it, a part dropped as
    /// covered is missing again (`retention::drops`).
    pub covered_by: BTreeSet<CommitId>,
    pub why: DropFor,
    /// A part dropped as covered: the wall ms from which a node that may purge it may delete its body at
    /// peers, `MAX_DRIFT` past its keep bound when it had one (0: at once). A local drop
    /// follows this node's clock alone; a delete at peers waits for every node's clock to agree
    /// (spec/history.md §4 Keep bounds).
    pub peer_delete_from: u64,
    /// A part dropped as covered: when it was replaced, judged while held (`Dating`). What its
    /// drop rested on: it stands while out of history by it (`retention::drops`), so a setting
    /// heard late that puts it back in history makes it missing, fetched back (spec/history.md
    /// §4 Fetched back). No earlier than nodes holding more judge it (spec/history.md §1
    /// Replaced at): at worst a body out of history at them is fetched back and judged again on
    /// arrival. Goes with the header.
    pub dated: Option<osis_base::Ts>,
    /// A `retention^.0` part dropped as covered: the setting it read as and its timeline stamp
    /// (`validity::note_settings`), so it stays in its thing's timeline (spec/history.md §3
    /// In force). Goes with the header.
    pub setting: Option<(osis_base::Ts, Arc<osis_schema::core_types::RetentionSetting>)>,
    /// A memory part vanished as superseded (spec/sync-compaction.md §2): its drop stands until a
    /// held part on its aspect falls here (`retention::memory::fell`). Never stored: memory
    /// commits are not.
    pub superseded: bool,
    /// A part dropped as covered that its blobs drop too (spec/sync-judgement.md §3 Per blob,
    /// `per_unit::bodies::strips`): set, for good, by the purge-on-replace verdict of its aspect
    /// (`retention::replace`) once a held valid snapshot reaches it by its tables
    /// while a setting purges on replace, or by a purge request standing on it
    /// (`retention::purge::purge_one`), so a strip is an event of the transaction making it true.
    pub strips: bool,
}

impl Dropped {
    pub(crate) fn as_cover(&self) -> bool {
        self.why == DropFor::Cover
    }
}

impl Hold {
    /// Part `ai` as stored: `head`'s dropped and stripped parts (its `Dropped` taken), then the
    /// meta row's `missing` bit (`index::meta_row`).
    pub(crate) fn stored(ai: usize, head: &mut index::RecordHead, missing: bool) -> Hold {
        if let Some(d) = head.dropped.remove(&ai) {
            Hold::Dropped(d)
        } else if head.stripped.contains(&ai) {
            Hold::Leftover { own_live: head.own_live.contains(&ai) }
        } else if missing {
            Hold::Missing(Missing::Plain)
        } else {
            Hold::Body
        }
    }
}

/// The writes one delta holds as its own: one delta of one node (`[lo, hi)`), a commit-form commit, or exact dots of
/// one node (writes snapshots carry, `ctrs` sorted).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Owned {
    /// Counters `lo..hi` of a session source (session form).
    Range { src: osis_crdt::Source, lo: u64, hi: u64 },
    Commit(CommitId),
    Dots { src: osis_crdt::Source, ctrs: Vec<u64> },
}

impl Owned {
    fn of_form(form: Form, author: ActorId, id: &CommitId, lo: u64, hi: u64) -> Owned {
        match form {
            Form::Commit => Owned::Commit(*id),
            f => Owned::Range { src: f.own_source(author, *id), lo, hi },
        }
    }
    pub fn of(h: &Header, id: &CommitId, ai: usize) -> Option<Owned> {
        let a = h.aspects.get(ai)?;
        Some(Owned::of_form(h.form, h.author(), id, a.lo, a.hi))
    }
    /// `of` from the commit's `View`.
    pub fn of_view(v: &View, id: &CommitId, ai: usize) -> Option<Owned> {
        let a = v.aspects.get(ai)?;
        Some(Owned::of_form(v.form, v.author, id, a.lo, a.hi))
    }
    /// Whether `d` (an origin dot, never `Derived`) belongs to this delta.
    pub fn owns(&self, d: &Dot) -> bool {
        match (self, d.src.kind()) {
            (Owned::Range { src, lo, hi }, _) => d.src == *src && *lo <= d.ctr && d.ctr < *hi,
            (Owned::Commit(c), SourceKind::Commit(x)) => c == x,
            (Owned::Dots { src, ctrs }, _) => d.src == *src && ctrs.binary_search(&d.ctr).is_ok(),
            _ => false,
        }
    }
    /// Whether a dot of `src` with a counter in `lo..hi` belongs to this delta.
    pub fn owns_range(&self, src: &osis_crdt::Source, lo: u64, hi: u64) -> bool {
        match (self, src.kind()) {
            (Owned::Range { src: s, lo: a, hi: b }, _) => s == src && lo < *b && *a < hi,
            (Owned::Commit(c), SourceKind::Commit(x)) => c == x,
            (Owned::Dots { src: s, ctrs }, _) => s == src && ctrs.get(ctrs.partition_point(|c| *c < lo)).is_some_and(|c| *c < hi),
            _ => false,
        }
    }
}
