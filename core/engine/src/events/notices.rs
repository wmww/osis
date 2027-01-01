//! Notifications in memory (notes/notifications.md, Coalescing and the bound): what the
//! node noted and has yet to write as fires of `notification~0` on its node root
//! (`Engine::write_notifications`). One open report per (kind, subject), at most `SUBJECTS` per
//! kind, the rest of a kind in one overflow report: a report's first occurrence is a fire, later
//! ones raise its count, written as an edit at intervals doubling from `FIRST_EDIT_MS` up to
//! `QUIET_MS`; `QUIET_MS` without one closes it. So notification commits per kind are bounded
//! by a rate whatever a flood's volume or number of sources.

use osis_base::{ActorId, CommitId, Mono, Tid, Weak};
use osis_schema::core_types::NotificationKind as K;
use std::collections::{BTreeMap, BTreeSet};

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

/// One occurrence as noted: what happened, for a person and for a developer, and what it names, as its kind says
/// (schema/core.osis `notification_kind`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub kind: K,
    pub message: String,
    pub details: String,
    pub things: Vec<Weak>,
    pub actors: Vec<ActorId>,
    pub commit: Option<CommitId>,
}

/// Why data from another node was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not a well-formed commit, or failing its own checks.
    Malformed,
    /// One session's counters used twice.
    DoubleSigned,
    /// A creation record colliding with a held one for the same tid.
    CollidingRecord,
}

impl Note {
    pub fn new(kind: K, message: impl Into<String>, details: impl Into<String>) -> Note {
        Note { kind, message: message.into(), details: details.into(), things: Vec::new(), actors: Vec::new(), commit: None }
    }

    fn on(mut self, things: impl IntoIterator<Item = Tid>) -> Note {
        self.things = things.into_iter().map(Weak).collect();
        self
    }

    fn by(mut self, actors: impl IntoIterator<Item = ActorId>) -> Note {
        self.actors = actors.into_iter().collect();
        self
    }

    fn of(mut self, commit: impl Into<Option<CommitId>>) -> Note {
        self.commit = commit.into();
        self
    }

    /// Whether it is of `kind` and names `thing`.
    pub fn about(&self, kind: K, thing: Tid) -> bool {
        self.kind == kind && self.things.contains(&Weak(thing))
    }

    /// Data from another node refused.
    pub fn refused(reason: Refusal, author: Option<ActorId>, things: Vec<Tid>, commit: Option<CommitId>, details: impl Into<String>) -> Note {
        let message = match reason {
            Refusal::Malformed => "Data from another device was refused: it is malformed.",
            Refusal::DoubleSigned => "Data from another device was refused: its writer signed two different changes as one.",
            Refusal::CollidingRecord => "Data from another device was refused: it claims a thing this device already knows as another.",
        };
        Note::new(K::Refused, message, details).on(things).by(author).of(commit)
    }

    /// A commit set aside for a fault of this node.
    pub fn fault(things: Vec<Tid>, commit: Option<CommitId>, details: impl Into<String>) -> Note {
        let message = "This device failed to apply data from another device, for a fault of its own (a bug, or damaged storage). It tries again when opened. Worth reporting as a bug.";
        Note::new(K::Fault, message, details).on(things).of(commit)
    }

    /// A commit of a newer format.
    pub fn parked(things: Vec<Tid>, commit: CommitId, author: Option<ActorId>) -> Note {
        Note::new(K::Parked, "Data from a newer version of osis waits here: an update may read it.", "").on(things).by(author).of(commit)
    }

    /// Own commits turned invalid.
    pub fn own_write_invalid(commit: CommitId, things: Vec<Tid>) -> Note {
        Note::new(K::OwnWriteInvalid, "A change made on this device no longer counts (its writer lost the role to make it). Make it again if it still matters.", "").on(things).of(commit)
    }

    /// Read access lost.
    pub fn lost_access(thing: Tid, details: impl Into<String>) -> Note {
        Note::new(K::LostAccess, "This device can no longer read a thing: its access was revoked.", details).on([thing])
    }

    /// A write made in the background that could not commit, and waits.
    pub fn uncommitted(things: Vec<Tid>, details: impl Into<String>) -> Note {
        Note::new(K::Uncommitted, "A change made in the background could not be saved yet. It is tried again.", details).on(things)
    }

    /// One party of a fork on `thing`: in `commit`, `author` took from `from`.
    pub fn fork(thing: Tid, author: ActorId, from: Option<ActorId>, commit: CommitId) -> Note {
        Note::new(K::Fork, "People revoked each other from a thing, none having seen the other's revoke. Choose whose revoke stands on this device.", "").on([thing]).by([author].into_iter().chain(from)).of(commit)
    }

    /// One party of a fork of `actor`'s keys.
    pub fn key_fork(actor: ActorId, succession: CommitId) -> Note {
        Note::new(K::Fork, "The keys of someone were replaced twice, neither having seen the other. Choose which keys this device goes by.", "").by([actor]).of(succession)
    }

    /// Stranded on `thing`; `by`: whose writes stranded it.
    pub fn stranded(thing: Tid, by: &BTreeSet<ActorId>) -> Note {
        Note::new(K::Stranded, "This device cannot read new changes of a thing until someone with access to it is online.", "").on([thing]).by(by.iter().copied())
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
        Note::new(K::Mismatch, "A value of a thing did not have the type this app reads, and was left out.", details).on([thing])
    }

    /// A large value of `thing` could not be read.
    pub fn unreadable(thing: Tid, details: impl Into<String>) -> Note {
        Note::new(K::Unreadable, "Part of a large value of a thing could not be read yet, and was left out.", details).on([thing])
    }

    /// `thing` holds a strong to `target`, not held here.
    pub fn not_held(thing: Tid, target: Tid) -> Note {
        Note::new(K::NotHeld, "A thing refers to a thing this device does not have, so it does not sync it.", "").on([thing, target])
    }

    /// A file of the store that others can read.
    pub fn store_readable(details: impl Into<String>) -> Note {
        Note::new(K::StoreReadable, "This device's data store can be read by other users of the device.", details)
    }

    /// The last session did not close.
    pub fn unclosed() -> Note {
        Note::new(K::Unclosed, "The last session ended without closing (a crash, a power cut, or a failed write). What was saved is kept.", "")
    }

    /// What its report is per (`SUBJECTS`): whose data was refused or waits, else the thing it is about, else the actor; none for
    /// a kind about the node.
    fn subject(&self) -> Option<Subject> {
        let (actor, thing) = (self.actors.first().map(|a| Subject::Actor(*a)), self.things.first().map(|w| Subject::Thing(w.0)));
        if matches!(self.kind, K::Refused | K::Parked) { actor.or(thing) } else { thing.or(actor) }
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

/// A report's key: its kind, its subject, whether it is the kind's overflow report (whose
/// subject is none).
pub type Key = (K, Option<Subject>, bool);

/// The open reports, by key.
#[derive(Clone, Debug, Default)]
pub struct Notices {
    open: BTreeMap<Key, Report>,
}

impl Notices {
    /// Notes one occurrence at `now`.
    pub fn note(&mut self, n: Note, now: Mono) {
        let kind = n.kind;
        self.close_quiet(now);
        let subject = n.subject();
        let key = if self.open.contains_key(&(kind, subject, false)) || self.subjects(kind) < SUBJECTS { (kind, subject, false) } else { (kind, None, true) };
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

    fn subjects(&self, kind: K) -> usize {
        self.open.range((kind, None, false)..).take_while(|(k, _)| k.0 == kind).filter(|(k, _)| !k.2).count()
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
        Note::mismatch(Tid::from_bytes([n; 24]), "")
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
        n.note(Note::callback(""), Mono(1));
        let due = n.due(Mono(1), false);
        assert_eq!(due.len(), SUBJECTS + 2, "SUBJECTS reports, an overflow, the callback");
        let total: u64 = due.iter().filter(|(k, _)| k.0 == K::Mismatch).map(|(_, r)| r.count).sum();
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
