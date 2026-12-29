//! Notifications in memory (notes/notifications.md, Coalescing and the bound): what the
//! node noted and has yet to write as fires of `notification~0` on its node root
//! (`Engine::write_notifications`). One open report per (kind, subject), at most `SUBJECTS` per
//! kind, the rest of a kind in one overflow report: a report's first occurrence is a fire, later
//! ones raise its count, written as an edit at intervals doubling from `FIRST_EDIT_MS` up to
//! `QUIET_MS`; `QUIET_MS` without one closes it. So notification commits per kind are bounded
//! by a rate whatever a flood's volume or number of sources.

use osis_base::{ActorId, CommitId, Mono, Tid, Weak};
use osis_schema::core_types::NotificationKind as K;
use osis_schema::core_types::{About, ForkFound, KeyFork, NotificationKind, OwnWriteInvalid, Parked, Refusal, Refused, StoreNote, StoreReport, Stranded, Things};
use std::collections::{BTreeMap, BTreeSet};

/// `things` as weaks.
pub fn weaks(things: impl IntoIterator<Item = Tid>) -> BTreeSet<Weak> {
    things.into_iter().map(Weak).collect()
}

/// Open reports per kind naming a subject of their own; past it, one overflow report per kind. A
/// resource bound: at 0 every report of a kind is the overflow's, at infinity a flood from k
/// sources is k commits.
pub const SUBJECTS: usize = 8;
/// The first interval before an edit of a report; each later one doubles, up to `QUIET_MS`. At
/// 0 every occurrence while one is due is an edit; at infinity a count is never written after
/// the first.
pub const FIRST_EDIT_MS: u64 = 1_000;
/// The longest interval between edits of a report, and the quiet that closes one. At 0 every
/// occurrence opens a report; at infinity a report never closes and its edits never stop
/// doubling apart.
pub const QUIET_MS: u64 = 3_600_000;

/// One occurrence as noted: what happened, for a person and for a developer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub kind: NotificationKind,
    pub message: String,
    pub details: String,
}

impl Note {
    pub fn new(kind: NotificationKind, message: impl Into<String>, details: impl Into<String>) -> Note {
        Note { kind, message: message.into(), details: details.into() }
    }

    /// Data from another node refused.
    pub fn refused(reason: Refusal, author: Option<ActorId>, things: Vec<Tid>, commit: Option<CommitId>, details: impl Into<String>) -> Note {
        let message = match reason {
            Refusal::Malformed => "Data from another device was refused: it is malformed.",
            Refusal::DoubleSigned => "Data from another device was refused: its writer signed two different changes as one.",
            Refusal::CollidingRecord => "Data from another device was refused: it claims a thing this device already knows as another.",
        };
        Note::new(K::Refused(Refused { reason, author: author, things: weaks(things), commit }), message, details)
    }

    /// A commit set aside for a fault of this node.
    pub fn fault(things: Vec<Tid>, commit: Option<CommitId>, details: impl Into<String>) -> Note {
        let message = "This device failed to apply data from another device, for a fault of its own (a bug, or damaged storage). It tries again when opened. Worth reporting as a bug.";
        Note::new(K::Store(StoreNote { reason: StoreReport::Fault, things: weaks(things), commit }), message, details)
    }

    /// A commit of a newer format.
    pub fn parked(things: Vec<Tid>, commit: CommitId, author: Option<ActorId>) -> Note {
        Note::new(K::Parked(Parked { things: weaks(things), commit: Some(commit), author: author }), "Data from a newer version of osis waits here: an update may read it.", "")
    }

    /// Own commits turned invalid.
    pub fn own_write_invalid(commit: CommitId, things: Vec<Tid>) -> Note {
        Note::new(K::OwnWriteInvalid(OwnWriteInvalid { commit, things: weaks(things) }), "A change made on this device no longer counts (its writer lost the role to make it). Make it again if it still matters.", "")
    }

    /// Read access lost.
    pub fn lost_access(thing: Tid, details: impl Into<String>) -> Note {
        Note::new(K::LostAccess(About { thing: Weak(thing) }), "This device can no longer read a thing: its access was revoked.", details)
    }

    /// A write made in the background that could not commit, and waits.
    pub fn uncommitted(things: Vec<Tid>, details: impl Into<String>) -> Note {
        Note::new(K::Uncommitted(Things { things: weaks(things) }), "A change made in the background could not be saved yet. It is tried again.", details)
    }

    /// A fork found.
    pub fn fork(x: ForkFound) -> Note {
        Note::new(K::Fork(x), "People revoked each other from a thing, none having seen the other's revoke. Choose whose revoke stands on this device.", "")
    }

    /// A fork of an actor's keys.
    pub fn key_fork(x: KeyFork) -> Note {
        Note::new(K::KeyFork(x), "The keys of someone were replaced twice, neither having seen the other. Choose which keys this device goes by.", "")
    }

    /// Stranded on `thing`; `by`: whose writes stranded it.
    pub fn stranded(thing: Tid, by: &BTreeSet<ActorId>) -> Note {
        Note::new(K::Stranded(Stranded { thing: Weak(thing), by: by.iter().copied().collect() }), "This device cannot read new changes of a thing until someone with access to it is online.", "")
    }

    /// This node's clock and a peer's differ.
    pub fn clock_skew(details: impl Into<String>) -> Note {
        Note::new(K::ClockSkew, "This device's clock and another device's differ by more than a few seconds: one of them is wrong. Fix this device's clock if it is this one.", details)
    }

    /// An app callback panicked.
    pub fn callback(details: impl Into<String>) -> Note {
        Note::new(K::Callback, "An app callback failed (a bug in the app).", details)
    }

    /// A stored value of `thing` did not match the reader's type.
    pub fn mismatch(thing: Tid, details: impl Into<String>) -> Note {
        Note::new(K::Mismatch(About { thing: Weak(thing) }), "A value of a thing did not have the type this app reads, and was left out.", details)
    }

    /// A large value of `thing` could not be read.
    pub fn unreadable(thing: Tid, details: impl Into<String>) -> Note {
        Note::new(K::Unreadable(About { thing: Weak(thing) }), "Part of a large value of a thing could not be read yet, and was left out.", details)
    }

    /// `thing` holds a strong to `target`, not held here.
    pub fn not_held(thing: Tid, target: Tid) -> Note {
        Note::new(K::NotHeld(osis_schema::core_types::NotHeld { thing: Weak(thing), target: Weak(target) }), "A thing refers to a thing this device does not have, so it does not sync it.", "")
    }

    /// About the local store, naming nothing.
    pub fn store(reason: StoreReport, details: impl Into<String>) -> Note {
        let message = match reason {
            StoreReport::Readable => "This device's data store can be read by other users of the device.",
            StoreReport::Fault => "This device failed to apply data, for a fault of its own.",
            StoreReport::Unclosed => "The last session ended without closing (a crash, a power cut, or a failed write). What was saved is kept.",
        };
        Note::new(K::Store(StoreNote { reason, things: BTreeSet::new(), commit: None }), message, details)
    }

    /// What its report is per (`SUBJECTS`): the thing it is about, or the author of what was
    /// refused; none for a kind about the node.
    fn subject(&self) -> Option<Subject> {
        let first = |s: &BTreeSet<Weak>| s.first().map(|w| Subject::Thing(w.0));
        match &self.kind {
            K::Fork(x) => Some(Subject::Thing(x.thing.0)),
            K::KeyFork(x) => Some(Subject::Actor(x.actor)),
            K::Stranded(x) => Some(Subject::Thing(x.thing.0)),
            K::LostAccess(x) | K::Mismatch(x) | K::Unreadable(x) => Some(Subject::Thing(x.thing.0)),
            K::Refused(x) => x.author.map(Subject::Actor).or_else(|| first(&x.things)),
            K::Store(x) => first(&x.things),
            K::OwnWriteInvalid(x) => first(&x.things),
            K::Uncommitted(x) => first(&x.things),
            K::NotHeld(x) => Some(Subject::Thing(x.thing.0)),
            K::Parked(x) => x.author.map(Subject::Actor).or_else(|| first(&x.things)),
            K::ClockSkew | K::Callback => None,
        }
    }
}

/// What a report is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    Thing(Tid),
    Actor(ActorId),
}

/// An open report.
#[derive(Clone, Debug)]
pub struct Report {
    /// Its first occurrence (an overflow report's: the first past `SUBJECTS`).
    pub note: Note,
    /// Occurrences, and of them those written.
    pub count: u64,
    pub written: u64,
    pub first: Mono,
    pub last: Mono,
    /// Its fire, once written.
    pub id: Option<CommitId>,
    /// When its next edit may be written, and the interval after that one.
    next: Mono,
    gap: u64,
    /// The overflow report of its kind.
    pub overflow: bool,
}

impl Report {
    fn open(note: Note, now: Mono, overflow: bool) -> Report {
        Report { note, count: 1, written: 0, first: now, last: now, id: None, next: now, gap: FIRST_EDIT_MS, overflow }
    }

    /// Whether it is to be written at `now`: its fire, or an edit due (any count not written,
    /// `closing`).
    fn due(&self, now: Mono, closing: bool) -> bool {
        self.id.is_none() || (self.count > self.written && (closing || self.next <= now))
    }
}

/// A report's key: its kind's case, its subject, whether it is the kind's overflow report (whose
/// subject is none).
pub type Key = (u64, Option<Subject>, bool);

/// The open reports, by key.
#[derive(Clone, Debug, Default)]
pub struct Notices {
    open: BTreeMap<Key, Report>,
}

impl Notices {
    /// Notes one occurrence at `now`.
    pub fn note(&mut self, n: Note, now: Mono) {
        let case = n.kind.case();
        self.close_quiet(now);
        let subject = n.subject();
        let key = if self.open.contains_key(&(case, subject, false)) || self.subjects(case) < SUBJECTS { (case, subject, false) } else { (case, None, true) };
        match self.open.get_mut(&key) {
            Some(r) => {
                r.count = r.count.saturating_add(1);
                r.last = now;
            }
            None => {
                self.open.insert(key, Report::open(n, now, key.2));
            }
        }
    }

    fn subjects(&self, case: u64) -> usize {
        self.open.range((case, None, false)..(case.saturating_add(1), None, false)).filter(|(k, _)| !k.2).count()
    }

    /// Drops the reports quiet for `QUIET_MS` with every occurrence written.
    fn close_quiet(&mut self, now: Mono) {
        self.open.retain(|_, r| r.count > r.written || r.id.is_none() || now.0.saturating_sub(r.last.0) < QUIET_MS);
    }

    /// The reports to write at `now`, by key; `closing`: every count not yet written.
    pub fn due(&mut self, now: Mono, closing: bool) -> Vec<(Key, Report)> {
        self.close_quiet(now);
        self.open.iter().filter(|(_, r)| r.due(now, closing)).map(|(k, r)| (*k, r.clone())).collect()
    }

    /// Report `k` was written at `now` as `id` (its fire, or an edit of it) covering `count`.
    pub fn written(&mut self, k: &Key, id: CommitId, count: u64, now: Mono) {
        if let Some(r) = self.open.get_mut(k) {
            r.id = Some(id);
            r.written = count;
            r.next = Mono(now.0.saturating_add(r.gap));
            r.gap = r.gap.saturating_mul(2).min(QUIET_MS);
        }
    }

    /// Drops report `k` (its write was refused: the setting keeps none, or the node closed).
    pub fn drop_report(&mut self, k: &Key) {
        self.open.remove(k);
    }

    /// When the next edit is due, if one waits.
    pub fn next_due(&self) -> Option<Mono> {
        self.open.values().filter(|r| r.count > r.written || r.id.is_none()).map(|r| if r.id.is_none() { r.first } else { r.next }).min()
    }

    /// Every open report (tests: what was noted).
    pub fn reports(&self) -> impl Iterator<Item = &Report> {
        self.open.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    fn mismatch(n: u8) -> Note {
        Note::new(NotificationKind::Mismatch(About { thing: Weak(Tid::from_bytes([n; 24])) }), "m", "")
    }

    // notes/notifications.md, Coalescing: past SUBJECTS subjects a kind goes to one
    // overflow report; counts stay exact
    #[test]
    fn subjects_past_the_bound_overflow() {
        let mut n = Notices::default();
        for _ in 0..3 {
            for s in 0..(SUBJECTS as u8 + 5) {
                n.note(mismatch(s), Mono(1));
            }
        }
        n.note(Note::new(NotificationKind::Callback, "c", ""), Mono(1));
        let due = n.due(Mono(1), false);
        assert_eq!(due.len(), SUBJECTS + 2, "SUBJECTS reports, an overflow, the callback");
        let total: u64 = due.iter().filter(|(k, _)| k.0 == 8).map(|(_, r)| r.count).sum();
        assert_eq!(total, 3 * (SUBJECTS as u64 + 5));
    }

    // an edit waits for its interval, which doubles; a quiet report closes
    #[test]
    fn edits_double_apart_and_quiet_closes() {
        let mut n = Notices::default();
        n.note(mismatch(1), Mono(0));
        let (k, r) = n.due(Mono(0), false).remove(0);
        n.written(&k, CommitId([1; 32]), r.count, Mono(0));
        n.note(mismatch(1), Mono(10));
        assert!(n.due(Mono(10), false).is_empty(), "not before its interval");
        assert_eq!(n.next_due(), Some(Mono(FIRST_EDIT_MS)));
        let (k, r) = n.due(Mono(FIRST_EDIT_MS), false).remove(0);
        assert_eq!(r.count, 2);
        n.written(&k, CommitId([1; 32]), r.count, Mono(FIRST_EDIT_MS));
        n.note(mismatch(1), Mono(FIRST_EDIT_MS + 1));
        assert_eq!(n.next_due(), Some(Mono(3 * FIRST_EDIT_MS)), "the interval doubled");
        let (k, r) = n.due(Mono(3 * FIRST_EDIT_MS), false).remove(0);
        n.written(&k, CommitId([1; 32]), r.count, Mono(3 * FIRST_EDIT_MS));
        assert_eq!(n.next_due(), None);
        n.note(mismatch(1), Mono(FIRST_EDIT_MS + 1 + QUIET_MS));
        let due = n.due(Mono(FIRST_EDIT_MS + 1 + QUIET_MS), false);
        assert_eq!((due.len(), due[0].1.id), (1, None), "a quiet report closed: a new one opens");
    }
}
