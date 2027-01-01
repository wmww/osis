//! What a node holds, judged (spec/validity.md, spec/actors.md): `Perm`. Every grant write is judged by its reasons
//! (`judge`), under a set of trusted takings; whose a commit is by its actor's keys (`actors`) and the words for it; a delta
//! by a point query on that (`look`, `content`), and a purge request's roles as a delta of it needing each role
//! (spec/history.md §2 Holding a role). Which deltas a request names is the engine's.

use crate::actors::{Actors, KeyFork, Keys, InnerAuthor, Moved, Succession};
use crate::content::{self, MemStore, Store};
use crate::could::Lacks;
use crate::judge::{self, Reading, Verdict};
use crate::look::{self, Look, Side, Values};
use crate::parts::{self, giving, slot, taking, Act, Item, Key, Parts, E, END, FIRST};
use crate::types::{Commit, Content, Grant, PartKind, RequestRoles, WriteId};
use osis_base::flat::Set;
use osis_base::{ActorId, ActingKeyId, CommitId, Role, SuccessionId, Tid};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

/// The forks a node lists (spec/validity.md §5.2), each its takings: those open, and those its trust settled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Forks {
    pub open: Vec<BTreeSet<WriteId>>,
    pub settled: Vec<BTreeSet<WriteId>>,
    /// Those of actors' keys (spec/actors.md §3.3).
    pub keys: Vec<KeyFork>,
}

/// What a node keeps of its sides across restarts, beside what it holds (spec/validity.md §5.1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// Of the trust set, what may be read otherwise by who trusts nothing: takings, and successions with rivals.
    pub takings: BTreeSet<WriteId>,
    pub successions: BTreeSet<SuccessionId>,
    /// The successions made by who is out, of actors whose keys are forked.
    pub out: BTreeSet<SuccessionId>,
    /// The things read once, and the hidden role commits a user took as authored (spec/actors.md §5.4).
    pub read: BTreeSet<Tid>,
    pub taken: BTreeSet<CommitId>,
}

/// What an update changed in the node's own reading. A delta's verdict can change only where: it is in `parts` (new), its
/// author's grant is in `grants` at a key before its position, or in `cuts` at a key at or after it, its keys are in `signed`, or its commit is in
/// `named`. A request's roles change only there too. Whether a delta that is not valid is
/// shown by a snapshot's copy (`Content::Copied`) may change besides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changed {
    /// The new parts, and the grant writes that came to apply or no more.
    pub parts: BTreeSet<WriteId>,
    /// Per grant (actor, target), the earliest key from which what it gives may have changed.
    pub grants: BTreeMap<(ActorId, Tid), Key>,
    /// Per grant, the latest key of a lowering that came or went, or before which what it gives may have changed.
    pub cuts: BTreeMap<(ActorId, Tid), Key>,
    /// Commits the words for which moved: named by a list that came or went, or resting on a grant that moved, carried by a snapshot a held list names that came, went or changed what it
    /// carries; an own cover a lowering of its author lists that came to stand or no more.
    pub named: BTreeSet<CommitId>,
    /// The actors whose sets of keys, or which of them the node goes by, are others.
    pub actors: BTreeSet<ActorId>,
    /// Per actor and key, the ms after which commits signed with it came that may be its actor's no more, or now.
    pub signed: BTreeMap<(ActorId, ActingKeyId), u64>,
    /// What may be taken by a succession's date, or no more: per actor and key, the ms after which and by which it came, and on which thing
    /// (none: any). And the successions.
    pub dated: BTreeSet<(ActorId, ActingKeyId, u64, u64, Option<Tid>)>,
    pub dates: BTreeSet<SuccessionId>,
    /// The grants a write of which came or went as one that could have applied (`Perm::could`).
    pub could: BTreeSet<(ActorId, Tid)>,
}

impl Changed {
    /// Takes in what a later update changed.
    pub fn and(&mut self, o: Changed) {
        self.parts.extend(o.parts);
        for (g, k) in o.grants {
            let at = self.grants.entry(g).or_insert(k);
            *at = (*at).min(k);
        }
        for (g, k) in o.cuts {
            let at = self.cuts.entry(g).or_insert(k);
            *at = (*at).max(k);
        }
        for (k, t) in o.signed {
            let at = self.signed.entry(k).or_insert(t);
            *at = (*at).min(t);
        }
        self.actors.extend(o.actors);
        self.named.extend(o.named);
        self.dated.extend(o.dated);
        self.dates.extend(o.dates);
        self.could.extend(o.could);
    }
}

/// The held commits, judged under a trust set, reading delta facts through `S`.
#[derive(Clone)]
pub struct Perm<S: Store = MemStore> {
    pub(super) parts: Parts,
    /// The reading with nothing trusted (spec/validity.md §5.3), and the node's own where that leaves an act
    /// undecided: else they are one.
    open: Reading,
    own: Option<Reading>,
    /// The acts the two may read otherwise.
    apart: Set<Act>,
    /// What tells the sides apart, worked out when first asked (`Reading::parts`).
    parted: std::sync::OnceLock<Arc<Vec<Vec<judge::Part>>>>,
    /// The open forks of the node's own reading, worked out once while no act moves (`open_forks`).
    forked: Arc<OnceLock<Vec<BTreeSet<WriteId>>>>,
    /// The trust set (spec/validity.md §5.1): takings, held or not yet.
    trust: Set<WriteId>,
    /// The takings whose verdict and trust differ: they stand untrusted, or are trusted and fell.
    loose: BTreeSet<WriteId>,
    /// What a node held is given again (`resume`): what stands whatever it trusts counts as trusted.
    resuming: bool,
    pub(super) facts: content::Facts<S>,
    /// The things read once (spec/actors.md §5.4).
    read: Set<Tid>,
    unread: BTreeSet<Tid>,
    /// The hidden role commits a user took as authored.
    taken: Set<CommitId>,
    /// The things on which hidden role commits matter, and those that may, worked out when first asked.
    shown: OnceLock<(BTreeSet<Tid>, BTreeSet<CommitId>)>,
    /// This with nothing answered, worked out when first asked (`heeding_no_answer`).
    unheard: OnceLock<Arc<Perm<S>>>,
}

impl Default for Perm<MemStore> {
    fn default() -> Self {
        Perm::with_store(MemStore::default())
    }
}

/// One update of everything that moved.
#[derive(Clone, Copy, Default)]
pub struct Moves<'a> {
    /// The things whose record came, with the mint admin, or went.
    pub records: &'a [(Tid, Option<ActorId>)],
    /// The actors whose record came, with their first keys, or went.
    pub actors: &'a [(ActorId, Option<Keys>)],
    /// The commits no longer held, and those held now: each added or, where held already, replaced by the version given.
    pub gone: &'a [CommitId],
    pub commits: &'a [Commit],
    /// The successions, alike.
    pub gone_successions: &'a [SuccessionId],
    pub successions: &'a [Succession],
}

impl<S: Store + Clone> Perm<S> {
    /// Nothing held, delta facts kept in `store`.
    pub fn with_store(store: S) -> Perm<S> {
        Perm { parts: Parts::new(), open: Reading::default(), own: None, apart: Set::new(), parted: Default::default(), forked: Arc::default(), trust: Set::new(), loose: BTreeSet::new(), resuming: false, facts: content::Facts::new(store), read: Set::new(), unread: BTreeSet::new(), taken: Set::new(), shown: OnceLock::new(), unheard: OnceLock::new() }
    }

    /// Adds held commits (a commit already held is ignored).
    pub fn add(&mut self, commits: &[Commit]) -> Changed {
        let fresh: Vec<Commit> = commits.iter().filter(|c| !self.holds(&c.id)).cloned().collect();
        self.sync(&Moves { commits: &fresh, ..Moves::default() }, &BTreeMap::new())
    }

    /// Forgets held commits (a commit not held is ignored).
    pub fn forget(&mut self, ids: &[CommitId]) -> Changed {
        self.sync(&Moves { gone: ids, ..Moves::default() }, &BTreeMap::new())
    }

    /// Takes in `m`. Then, per commit of `carriers`, the held snapshots carrying it are those given (none for one
    /// that went): a snapshot's reading lists the commits it carries among those held when it is read, and a carried
    /// commit that comes or goes later moves that list by itself alone.
    pub fn sync(&mut self, m: &Moves<'_>, carriers: &BTreeMap<CommitId, Vec<WriteId>>) -> Changed {
        let mut seen = BTreeSet::new();
        let given: Vec<&Commit> = m.commits.iter().filter(|c| seen.insert(c.id)).collect();
        let was = (self.parts.clone(), self.reading().clone());
        self.parts.begin();
        (self.shown, self.unheard) = Default::default();
        for (t, a) in m.records {
            self.parts.set_record(*t, *a);
            // (a thing let go is read no more)
            if a.is_none() {
                self.read.remove(t);
                self.unread.remove(t);
            } else if !self.read.contains(t) {
                self.unread.insert(*t);
            }
        }
        // (one given again as it is held is no news)
        let (same, successions): (Vec<&Succession>, Vec<&Succession>) = m.successions.iter().partition(|s| self.parts.actors.succession(&s.id) == Some(*s));
        let same: BTreeSet<SuccessionId> = same.iter().map(|s| s.id).collect();
        let successions: Vec<Succession> = successions.into_iter().cloned().collect();
        let gone: Vec<SuccessionId> = m.gone_successions.iter().chain(successions.iter().map(|s| &s.id)).filter(|c| self.parts.actors.holds(c) && !same.contains(c)).copied().collect();
        let moved = if m.actors.is_empty() && gone.is_empty() && successions.is_empty() { Moved::default() } else { self.parts.move_actors(|a, worded| a.sync(m.actors, &gone, &successions, worded)) };
        self.parts.sign_again(&moved.keys, &BTreeSet::new());
        self.parts.follow_answers(gone.iter().copied().chain(successions.iter().map(|s| s.id)));
        let held: BTreeSet<CommitId> = given.iter().map(|c| c.id).chain(m.gone.iter().copied()).filter(|c| self.holds(c)).collect();
        let held: Vec<CommitId> = held.into_iter().collect();
        let lists: BTreeSet<CommitId> = held.iter().flat_map(|c| self.parts.commits.get(c)).flat_map(|v| v.iter()).filter_map(|&s| self.parts.it(s).list.as_ref()).flat_map(|l| l.commits().iter().copied()).collect();
        let mut answers = self.parts.answers_of(&held);
        self.parts.forget(&held);
        let mut taken = self.facts.forget(&held, lists);
        self.parts.take(&given);
        let t = self.facts.take(&given);
        (taken.role, taken.deltas) = (t.role, t.deltas);
        taken.listed.extend(t.listed);
        taken.snapshots.extend(t.snapshots);
        for (c, by) in carriers {
            let moved = self.facts.set_carriers(c, by);
            taken.snapshots.extend(moved.into_iter().map(|s| (s, vec![*c])));
        }
        answers.extend(self.parts.answers_of(&given.iter().map(|c| c.id).collect::<Vec<_>>()));
        taken.answers = answers;
        // (words against a succession say something from when it comes)
        self.turn(&was, moved, taken)
    }

    /// Judges what moved, from what it was.
    fn turn(&mut self, was: &(Parts, Reading), signed: Moved, mut taken: content::Taken) -> Changed {
        (self.shown, self.unheard) = Default::default();
        self.parts.settle_could();
        let moved = self.judge();
        let answers = std::mem::take(&mut taken.answers);
        let mut ch = self.finish(&was.0, &was.1, moved, taken);
        // a word whose own author moved may speak otherwise for content
        let words = self.parts.signed(&signed.keys).into_iter().filter(|&s| self.parts.it(s).speaks());
        ch.named.extend(words.flat_map(|s| self.parts.told_by(s)).collect::<Vec<_>>());
        ch.and(Changed { signed: signed.keys, actors: signed.actors, ..Changed::default() });
        self.tell_answers(&mut ch, answers);
        ch
    }

    /// What counts by having come in time goes by who answers `answers`, and by words told of, or whose author's grant moved.
    fn tell_answers(&self, ch: &mut Changed, mut answers: BTreeSet<(SuccessionId, Tid)>) {
        let grants = ch.grants.keys().filter_map(|g| self.parts.grant(&g.0, &g.1)).flat_map(|e| self.parts.ed(e).resting.iter()).map(|x| x.1);
        let named = ch.named.iter().filter_map(|c| self.parts.commits.get(c)).flat_map(|v| v.iter().copied());
        answers.extend(grants.chain(named).flat_map(|s| self.parts.answers(s)));
        for (s, on) in answers.into_iter().filter(|s| self.parts.actors.is_gone_by(&s.0)) {
            let f = self.parts.actors.succession(&s).map(|s| s.actor);
            // (what it hides may lack an answer no more, or again)
            ch.named.extend(self.parts.doubt.iter().map(|&x| self.parts.it(x)).filter(|it| Some(it.author) == f && it.on == on).map(|it| it.id.0));
            ch.dated.extend(self.parts.actors.late_by(&s, true).into_iter().filter_map(|(k, after, by)| Some((f?, k, after, by, Some(on)))));
        }
    }

    /// Another way to read whose commits are: `f` moves it.
    fn sign(&mut self, f: impl FnOnce(&mut Parts) -> (Moved, BTreeSet<CommitId>)) -> Changed {
        let was = (self.parts.clone(), self.reading().clone());
        self.parts.begin();
        let (moved, commits) = f(&mut self.parts);
        if moved.actors.is_empty() && commits.is_empty() {
            return Changed::default();
        }
        self.parts.sign_again(&moved.keys, &commits);
        let mut ch = self.turn(&was, moved, content::Taken::default());
        ch.named.extend(commits.iter().flat_map(|c| self.parts.commits.get(c)).flat_map(|v| v.iter()).flat_map(|&s| self.parts.told_by(s)));
        ch.parts.extend(commits.iter().flat_map(|c| self.facts.of_commit(c)));
        self.tell_answers(&mut ch, self.parts.answers_of(&commits.iter().copied().collect::<Vec<_>>()));
        ch
    }

    /// Brings the readings to the parts held: the acts whose verdict may have moved in the node's own.
    fn judge(&mut self) -> BTreeSet<Act> {
        let p = &self.parts;
        if !(p.due.new.is_empty() && p.due.moved.is_empty() && p.due.gone.is_empty()) {
            self.forked = Arc::default();
        }
        let before = self.open.clone();
        self.parted = Default::default();
        let mut moved = self.open.update(p);
        // (what the open reading leaves undecided, or what the node trusts, may be read otherwise by the node's own)
        moved.extend(self.apart.iter());
        let due = &p.due;
        let mut own = self.own.take().unwrap_or(before);
        let new = due.gone.is_empty() && due.moved.is_subset(&due.new);
        let rests = self.loose.is_empty() && !due.new.iter().any(|&a| self.trust.contains(&p.it(slot(a)).id));
        let start = self.doubted();
        self.apart = start.open.clone();
        if !self.apart.is_empty() {
            self.own = Some(if new && own.takes_in(p, &due.new, rests) { own } else { self.settle(start).0 });
        }
        moved.extend(self.apart.iter());
        moved
    }

    /// The node's own reading.
    fn reading(&self) -> &Reading {
        self.own.as_ref().unwrap_or(&self.open)
    }

    pub(super) fn look(&self) -> Look<'_> {
        Look { p: &self.parts, r: self.reading(), side: Side::Own, one: &[] }
    }

    /// The reading asked as `side`.
    fn on(&self, side: Side) -> Look<'_> {
        match side {
            Side::Own => self.look(),
            Side::Of(i, j) if let Some(x) = self.parted().get(i).and_then(|v| v.get(j)) => Look { p: &self.parts, r: &x.r, side, one: &x.one },
            _ => Look { p: &self.parts, r: &self.open, side: if side == Side::Surely { side } else { Side::May }, one: &[] },
        }
    }

    fn parted(&self) -> &[Vec<judge::Part>] {
        self.parted.get_or_init(|| Arc::new(self.open.parts(&self.parts)))
    }

    /// What may be on some side (spec/validity.md §5.3): every side is in one of each of these. So what a question needs
    /// together, a whole path, must hold of one of each. Another `side` is itself alone.
    pub fn parts(&self, side: Side) -> Vec<Vec<Side>> {
        let of = |(i, v): (usize, &Vec<judge::Part>)| (0..v.len()).map(|j| Side::Of(i, j)).collect::<Vec<_>>();
        if side == Side::May { std::iter::once(vec![Side::Of(usize::MAX, 0)]).chain(self.parted().iter().enumerate().map(of).filter(|v| !v.is_empty())).collect() } else { vec![vec![side]] }
    }

    /// Whether `ask` holds, asked as `side`.
    fn holds_as(&self, side: Side, ask: impl Fn(&Look<'_>) -> bool) -> bool {
        self.parts(side).iter().all(|v| v.iter().any(|&s| ask(&self.on(s))))
    }

    // ---- hidden role commits (spec/actors.md §5.4) ----

    /// The held role commits that could have applied and are hidden: a grant write or words of theirs is their author's at
    /// no level it needs.
    pub fn hidden(&self) -> BTreeSet<CommitId> {
        let l = self.look();
        self.parts.doubt.iter().copied().filter(|&s| !l.is_mine(s)).map(|s| self.parts.it(s).id.0).collect()
    }

    /// This read with no succession answered (spec/actors.md §5.5): by it is told what there is to say. An answer ends what counts without a
    /// word, never the saying of one.
    pub(super) fn heeding_no_answer(&self) -> &Perm<S> {
        self.unheard.get_or_init(|| {
            let mut p = self.clone();
            p.parts.begin();
            p.parts.unanswer();
            p.judge();
            Arc::new(p)
        })
    }

    /// The things on which hidden role commits matter, and those of these that may (spec/actors.md §5.4).
    fn matter_on(&self) -> &(BTreeSet<Tid>, BTreeSet<CommitId>) {
        self.shown.get_or_init(|| {
            let hidden = self.hidden();
            if hidden.is_empty() {
                return Default::default();
            }
            let mut all = self.clone();
            all.show(&hidden);
            let l = self.look();
            let of = |s: &parts::Slot| !l.is_mine(*s) && !l.passed_over(*s, &|c| self.over(&all, c, self.parts.it(*s).on));
            let may: BTreeSet<CommitId> = self.parts.doubt.iter().filter(|s| of(s)).map(|&s| self.parts.it(s).id.0).collect();
            if may.is_empty() {
                return Default::default();
            }
            let mut perm = self.clone();
            let ch = perm.show(&may);
            // (the same parts, so the same acts by number)
            let [was, now] = [self.reading(), perm.reading()].map(|r| r.open.iter().copied().filter(|&a| self.parts.it(slot(a)).dated.is_none()).collect::<BTreeSet<Act>>());
            // (what a self-revoke would take of its author's is told by what it takes)
            let acts = |r: &Reading, (s, it): (parts::Slot, &Item)| [if it.leave { Verdict::Falls } else { r.verdict(giving(s)) }, r.verdict(taking(s))];
            (ch.parts.iter().filter_map(|id| perm.parts.part(id)).filter(|&x| acts(self.reading(), x) != acts(perm.reading(), x)).map(|x| x.1.on).chain(was.symmetric_difference(&now).map(|&a| self.parts.it(slot(a)).on)).collect(), may)
        })
    }

    /// Whether the question of what succession `c` hides on `on` is at an end: it is answered for acts by one whom nobody but its actor takes
    /// down there where all that is hidden is read as authored (`all`).
    fn over(&self, all: &Perm<S>, c: &SuccessionId, on: Tid) -> bool {
        let f = self.parts.actors.succession(c).map(|s| s.actor);
        self.parts.against.of(&(*c, on)).iter().any(|&w| {
            let taken = || all.parts.grant(&self.parts.it(w).author, &on).into_iter().flat_map(|e| all.reading().on(e, FIRST, END)).any(|x| {
                let it = all.parts.it(x);
                it.takes() && Some(it.author) != f && all.reading().verdict(taking(x)) == Verdict::Stands
            });
            self.look().speaks(w) && (all.look().speaks(w) || !taken())
        })
    }

    fn show(&mut self, commits: &BTreeSet<CommitId>) -> Changed {
        self.sign(|p| {
            for c in commits {
                p.forced.insert(*c);
            }
            (Moved::default(), commits.clone())
        })
    }

    /// The things on which other acts would stand were each hidden role commit read as authored, each with those of them it
    /// has.
    pub fn matters(&self) -> BTreeMap<Tid, BTreeSet<CommitId>> {
        let (on, may) = self.matter_on();
        let mut out: BTreeMap<Tid, BTreeSet<CommitId>> = BTreeMap::new();
        for &c in may {
            for &s in self.parts.commits.get(&c).iter().flat_map(|v| v.iter()) {
                if on.contains(&self.parts.it(s).on) {
                    out.entry(self.parts.it(s).on).or_default().insert(c);
                }
            }
        }
        out
    }

    /// The things pending here (spec/validity.md §5.4): with an act undecided, or never read and with a hidden role commit
    /// that matters.
    pub fn pending(&self) -> BTreeSet<Tid> {
        let mut out = self.undecided();
        // (on what it has read none does: that is most often all there are)
        if self.parts.doubt.iter().all(|&s| self.read.contains(&self.parts.it(s).on)) {
            return out;
        }
        out.extend(self.matters().into_keys().filter(|t| !self.read.contains(t)));
        out
    }

    /// The user's choice to take hidden role commit `c` as authored.
    pub fn take_as_authored(&mut self, c: CommitId) -> Changed {
        self.taken.insert(c);
        self.show(&[c].into())
    }

    /// The user's choice to read `t` without what is hidden there.
    pub fn read_without(&mut self, t: Tid) {
        self.read.insert(t);
        self.unread.remove(&t);
    }

    // ---- actors (spec/actors.md) ----

    pub fn actors(&self) -> &Actors {
        &self.parts.actors
    }

    /// Whether who wrote something at level `l` is in (spec/actors.md §6).
    pub fn is_in(&self, m: &InnerAuthor, l: Role) -> bool {
        self.last_role(&m.actor, &m.thing).0 >= Some(l)
            && (self.parts.actors.is_by_keys(&m.actor, &m.signed, l) || m.inner.as_ref().is_some_and(|i| self.is_in(i, l)))
    }

    /// Whether that one may be in on some side (spec/validity.md §5.3).
    pub fn may_be_in(&self, m: &InnerAuthor, l: Role) -> bool {
        self.holds_as(Side::May, |x| x.last_role(&(m.actor, m.thing)).0 >= Some(l))
            && (self.parts.actors.is_by_keys(&m.actor, &m.signed, l) || m.inner.as_ref().is_some_and(|i| self.may_be_in(i, l)))
    }

    /// Goes by the line of end `s` of an actor's keys alone: the user's choice.
    pub fn choose_keys(&mut self, s: &SuccessionId) -> Changed {
        self.sign(|p| (p.move_actors(|a, worded| a.choose(s, worded)), BTreeSet::new()))
    }

    /// Says who made ends of keys and is out (spec/actors.md §3.2), until that moves nothing. One out a second time stays so.
    fn leave_out(&mut self) -> Changed {
        // (those left out so far in this batch, and those left out a second time)
        let (mut ch, mut once, mut twice) = (Changed::default(), BTreeSet::new(), BTreeSet::new());
        let inner_authors: Vec<(SuccessionId, (Role, InnerAuthor))> = self.parts.actors.inner_authors().into_iter().map(|(s, l, m)| (s, (l, m))).collect();
        loop {
            let was: BTreeSet<SuccessionId> = self.parts.actors.out().iter().copied().collect();
            let mut are_in: BTreeMap<&(Role, InnerAuthor), bool> = BTreeMap::new();
            let mut is_in = |m| *are_in.entry(m).or_insert_with(|| self.is_in(&m.1, m.0));
            let mut out: BTreeSet<SuccessionId> = inner_authors.iter().filter(|(_, m)| !is_in(m)).map(|x| x.0).collect();
            out.extend(twice.iter().copied());
            if out == was {
                return ch;
            }
            for s in out.difference(&was) {
                if !once.insert(*s) {
                    twice.insert(*s);
                }
            }
            let next = self.sign(|p| (p.move_actors(|a, worded| a.set_out(out.iter().copied().collect(), worded)), BTreeSet::new()));
            ch.and(next);
        }
    }

    /// The end of a batch (spec/validity.md §5.1): rivals made by who is out are left out, then what stands and what is gone by
    /// is trusted, and what is not pending counts as read.
    pub fn end_batch(&mut self) -> Changed {
        let ch = self.leave_out();
        self.trust_what_stands();
        self.parts.actors.trust_path();
        let pending = self.pending();
        let (still, read): (BTreeSet<Tid>, BTreeSet<Tid>) = std::mem::take(&mut self.unread).into_iter().partition(|t| pending.contains(t));
        self.unread = still;
        self.read.extend(read);
        ch
    }

    /// What moved from (`parts`, `was`), `acts` those whose verdict may have.
    fn finish(&mut self, parts: &Parts, was: &Reading, acts: BTreeSet<Act>, taken: content::Taken) -> Changed {
        let due = std::mem::take(&mut self.parts.due);
        let mut ch = Changed { could: due.coulds.iter().map(|&e| self.parts.ed(e).name).collect(), ..Changed::default() };
        let (old, new) = (Look { p: parts, r: was, side: Side::Own, one: &[] }, Look { p: &self.parts, r: self.own.as_ref().unwrap_or(&self.open), side: Side::Own, one: &[] });
        // per grant, the earliest key it changed from, and the latest of a lowering that came or went
        let (mut from, mut cuts): (BTreeMap<E, Key>, BTreeMap<E, Key>) = (BTreeMap::new(), BTreeMap::new());
        // (a slot may have gone and another come: each by what held it then)
        let ids: BTreeSet<WriteId> = acts.iter().flat_map(|&a| [parts.it(slot(a)).id, self.parts.it(slot(a)).id]).collect();
        let mut loose = vec![];
        for id in ids {
            let part = |l: &Look<'_>| l.p.part(&id).map(|(s, it)| (it.clone(), [giving(s), taking(s)].map(|a| l.r.verdict(a))));
            let (o, n) = (part(&old), part(&new));
            let left = WriteId(id.0, id.1 | LEFT);
            let [back, on] = n.as_ref().filter(|x| x.0.takes()).map_or([false; 2], |x| [x.0.leave && x.1[0] == Verdict::Stands, x.1[1] == Verdict::Stands]);
            loose.extend([(id, on != self.trust.contains(&id)), (left, back != self.trust.contains(&left))]);
            // (what a succession takes by its date is told of by what that takes; that it is answered, of all it hid)
            if let Some(d) = o.as_ref().or(n.as_ref()).and_then(|x| x.0.dated) {
                // (so are the words it takes, and what they speak for)
                if o.as_ref().map(|x| x.1) != n.as_ref().map(|x| x.1) {
                    ch.named.extend([parts, &self.parts].into_iter().flat_map(|p| p.words_under(&id)));
                }
                if d.need == parts::Need::Words && o.as_ref().map(|x| x.1) != n.as_ref().map(|x| x.1) && let Some(f) = self.parts.actors.succession(&d.by).map(|s| s.actor) {
                    ch.dated.extend(self.parts.actors.late_by(&d.by, true).into_iter().map(|(k, after, by)| (f, k, after, by, Some(d.on))));
                }
                continue;
            }
            let (Some((it, stood)), moved) = (o.as_ref().or(n.as_ref()), o.as_ref().map(|x| x.1) != n.as_ref().map(|x| x.1)) else { continue };
            if n.is_some() && (o.is_none() || moved) {
                ch.parts.insert(id);
            }
            let stands = n.as_ref().is_some_and(|x| x.1.iter().any(|v| *v != Verdict::Falls));
            if !moved || !(stands || o.is_some() && stood.iter().any(|v| *v != Verdict::Falls)) {
                continue;
            }
            let at = from.entry(it.e).or_insert(it.key);
            *at = (*at).min(it.key);
            if it.lowering() {
                let at = cuts.entry(it.e).or_insert(it.key);
                *at = (*at).max(it.key);
            }
        }
        for c in &taken.role {
            ch.parts.extend(self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).map(|&s| self.parts.it(s)).filter(|it| !it.idle()).map(|it| it.id));
        }
        for &e in &due.records {
            from.insert(e, FIRST);
        }
        for (e, k) in from {
            let name = self.parts.ed(e).name;
            ch.grants.insert(name, k);
            let last = [&old, &new].into_iter().filter_map(|l| l.r.on(e, k, END).rev().map(|s| l.p.it(s)).find(|it| it.lowering()).map(|it| it.key)).chain(cuts.get(&e).copied()).max();
            ch.cuts.extend(last.map(|k| (name, k)));
        }
        for (id, on) in loose {
            if on { self.loose.insert(id) } else { self.loose.remove(&id) };
        }
        // a purge request reads the words of what rests on a grant that moved
        for e in ch.grants.keys().filter_map(|g| self.parts.grant(&g.0, &g.1)) {
            let on = self.parts.ed(e).resting.iter().filter(|x| self.parts.it(x.1).speaks());
            ch.named.extend(on.flat_map(|x| self.parts.told_by(x.1)));
        }
        // a list naming a snapshot names what it carries: of a list that came or went, and of a snapshot that came, went or changed while a list names it (one held,
        // or one that went with it)
        let through = self.facts.carried_by(&taken.listed);
        for (s, carried) in taken.snapshots {
            if taken.listed.contains(&s) || self.parts.named.contains_key(&s) {
                ch.named.extend(carried);
            }
        }
        // (a word named by one that came or went may stand otherwise, and so what it names)
        let words = taken.listed.iter().filter_map(|c| self.parts.commits.get(c)).flat_map(|v| v.iter().copied()).filter(|&s| self.parts.it(s).idle());
        ch.named.extend(words.flat_map(|s| self.parts.told_by(s)).collect::<Vec<_>>());
        ch.named.extend(taken.listed);
        ch.named.extend(through);
        let own = self.facts.own_listed(&self.parts, &ch.parts);
        ch.named.extend(own);
        ch.parts.extend(taken.deltas);
        // what a succession takes by its date goes by its actor's grant, and by who names it
        for s in ch.named.iter().filter_map(|c| self.parts.actors.named(c)).filter(|s| self.parts.actors.is_gone_by(&s.id)) {
            let late = self.parts.actors.late_by(&s.id, false);
            ch.dates.extend((!late.is_empty()).then_some(s.id));
            ch.dated.extend(late.into_iter().map(|(k, after, by)| (s.actor, k, after, by, None)));
        }
        for f in ch.grants.keys().map(|g| g.0).collect::<BTreeSet<ActorId>>() {
            let late = self.parts.actors.late(&f);
            if !late.is_empty() {
                ch.dated.extend(late.into_iter().map(|(k, after, by)| (f, k, after, by, None)));
                ch.dates.extend(self.parts.actors.goes_by(&f));
            }
        }
        ch
    }

    // ---- trust (spec/validity.md §5.1, §5.2) ----

    /// The trust set.
    pub fn trust(&self) -> &Set<WriteId> {
        &self.trust
    }

    /// What a node keeps of its sides.
    pub fn kept(&self) -> Kept {
        Kept {
            takings: self.apart.iter().filter(|&&a| judge::strikes(&self.parts, a)).map(|&a| taking_id(&self.parts, a)).filter(|w| self.trust.contains(w)).collect(),
            successions: self.parts.actors.answers(),
            out: self.parts.actors.out().iter().copied().collect(),
            read: self.read.iter().copied().collect(),
            taken: self.taken.iter().copied().collect(),
        }
    }

    /// Before anything is given: `k`, what a node kept. It is given what it held next, up to the end of a batch, and all
    /// that stands there whatever is trusted was trusted too.
    pub fn resume(&mut self, k: Kept) {
        self.trust = k.takings.into_iter().collect();
        self.read = k.read.into_iter().collect();
        self.taken = k.taken.into_iter().collect();
        self.parts.forced = self.taken.clone();
        self.parts.move_actors(|a, worded| a.set_out(k.out.into_iter().collect(), worded));
        self.parts.move_actors(|a, worded| a.set_trust(k.successions, worded));
        self.resuming = true;
    }

    /// Whether what a node held is still being given again.
    pub fn resuming(&self) -> bool {
        self.resuming
    }

    /// Whether trust may tell a reading from the open one.
    pub fn unsettled(&self) -> bool {
        !self.apart.is_empty()
    }

    /// The trust set becomes the takings that stand.
    fn trust_what_stands(&mut self) {
        self.resuming = false;
        let loose = std::mem::take(&mut self.loose);
        if loose.is_empty() {
            return;
        }
        (self.shown, self.unheard) = Default::default();
        for w in loose {
            if word(&self.parts, self.reading(), &w) == Verdict::Stands {
                self.trust.insert(w);
            } else {
                self.trust.remove(&w);
            }
        }
        // (what it trusts now stands: where that differs from the open reading, it was apart already)
        self.apart = self.doubted().open;
    }

    /// Replaces the trust set.
    pub fn set_trust(&mut self, trust: BTreeSet<WriteId>) -> Changed {
        let turned: Vec<WriteId> = trust.iter().filter(|w| !self.trust.contains(*w)).chain(self.trust.iter().filter(|w| !trust.contains(*w))).copied().collect();
        self.trust = trust.into_iter().collect();
        (self.shown, self.unheard) = Default::default();
        self.forked = Arc::default();
        self.parts.begin();
        let was = self.reading().clone();
        let mut moved: BTreeSet<Act> = self.apart.iter().copied().collect();
        let start = self.doubted();
        self.apart = start.open.clone();
        self.own = (!self.apart.is_empty()).then(|| self.settle(start).0);
        moved.extend(self.apart.iter());
        moved.extend(turned.iter().filter_map(|w| self.parts.ids.get(&whole(w))).map(|&s| taking(s)));
        let parts = self.parts.clone();
        self.finish(&parts, &was, moved, content::Taken::default())
    }

    /// The open reading with all open that this node's trust may settle otherwise.
    fn doubted(&self) -> Reading {
        self.trusting(&|w| self.trust.contains(w), &|_| false, |t| self.open.doubted(&self.parts, t))
    }

    /// `start` (`doubted`) settled on by this node's trust, and the loops that settled.
    fn settle(&self, start: Reading) -> (Reading, Vec<Vec<Act>>) {
        let was = start.clone();
        self.trusting(&|w| self.trust.contains(w) || self.resuming && word(&self.parts, &was, w) == Verdict::Stands, &|_| false, |t| start.under(&self.parts, t))
    }

    /// `f` of trust in what `trusts` holds, choosing what `picks` does.
    fn trusting<T>(&self, trusts: &dyn Fn(&WriteId) -> bool, picks: &dyn Fn(&WriteId) -> bool, f: impl FnOnce(&judge::Trust<'_>) -> T) -> T {
        let id = |a: Act| taking_id(&self.parts, a);
        f(&judge::Trust { trusts: &|a| trusts(&id(a)), picks: &|a| picks(&whole(&id(a))) })
    }

    /// The forks held. Cost: what is undecided in the open reading.
    pub fn forks(&self) -> Forks {
        let start = self.doubted();
        let keys = self.parts.actors.forks();
        if start.open.is_empty() {
            return Forks { keys, ..Forks::default() };
        }
        let (own, settled) = self.settle(start);
        // (one that reads alike with nothing trusted is over for everybody: spec/validity.md §1.5, 3)
        let apart = |l: &Vec<Act>| l.iter().any(|&a| own.verdict(a) != self.open.verdict(a));
        Forks { keys, open: self.open_forks().to_vec(), settled: settled.into_iter().filter(apart).map(|l| self.takings_in(l)).collect() }
    }

    /// The open ones of `forks`. Cost: what is undecided in the node's own reading, once until an act moves.
    pub fn open_forks(&self) -> &[BTreeSet<WriteId>] {
        self.forked.get_or_init(|| self.reading().forks(&self.parts).into_iter().map(|l| self.takings_in(l)).collect())
    }

    fn takings_in(&self, l: Vec<Act>) -> BTreeSet<WriteId> {
        l.into_iter().filter(|&a| judge::strikes(&self.parts, a)).map(|a| self.parts.it(slot(a)).id).collect()
    }

    /// The trust set choosing the takings `picks`, all as one choice, leaves: the takings that stand with them
    /// (spec/validity.md §5.2 Choosing).
    pub fn choosing(&self, picks: &BTreeSet<WriteId>) -> BTreeSet<WriteId> {
        let forks = self.forks();
        let mut trust: BTreeSet<WriteId> = self.trust.iter().copied().collect();
        for w in picks.iter().filter(|w| !forks.open.iter().any(|f| f.contains(w))) {
            for f in forks.settled.iter().filter(|f| f.contains(w)) {
                trust.retain(|t| !f.contains(&whole(t)));
            }
        }
        let own = self.trusting(&|w| trust.contains(w), &|w| picks.contains(w), |t| self.open.doubted(&self.parts, t).under(&self.parts, t)).0;
        self.parts.ids.values().flat_map(|&s| [giving(s), taking(s)]).filter(|&a| judge::strikes(&self.parts, a) && own.verdict(a) == Verdict::Stands).map(|a| taking_id(&self.parts, a)).collect()
    }

    pub(super) fn undecided_acts(&self) -> impl Iterator<Item = WriteId> + '_ {
        self.reading().open.iter().map(|&a| self.parts.it(slot(a)).id)
    }

    /// The user's choice of the takings `picks`, all as one choice (spec/validity.md §5.2).
    pub fn choose(&mut self, picks: &BTreeSet<WriteId>) -> Changed {
        let trust = self.choosing(picks);
        self.set_trust(trust)
    }

    /// Whether held commit `c` is known to be its author's on `on`, at the level its parts there need (spec/actors.md §4).
    pub fn authored(&self, c: &CommitId, on: &Tid) -> bool {
        self.is_authored(c, on)
    }

    /// Whether an act of a grant write of `on`'s things is undecided in the node's own reading, per thing.
    pub fn undecided(&self) -> BTreeSet<Tid> {
        self.reading().open.iter().map(|&a| self.parts.it(slot(a))).filter(|it| it.dated.is_none()).map(|it| it.on).collect()
    }

    // ---- readings ----

    /// Whether `c` is read exactly as given already (a commit with a grant write reads as
    /// changed), and `carriers` are the held snapshots carrying it:
    /// giving it again would change nothing.
    pub fn reads(&self, c: &Commit, carriers: &[WriteId]) -> bool {
        self.parts.commits.get(&c.id).is_some_and(|v| v.is_empty()) && c.word.is_none() && !c.parts.iter().any(|p| matches!(p.kind, PartKind::Grant(_))) && self.facts.reads(c) && self.facts.carriers_moved(&c.id, carriers).is_empty()
    }

    /// The mint admin of `t`, where its record is held.
    pub fn record(&self, t: &Tid) -> Option<ActorId> {
        self.parts.records.get(t).copied()
    }

    /// Whether commit `c` is held.
    pub fn holds(&self, c: &CommitId) -> bool {
        self.parts.commits.contains_key(c)
    }

    /// Whether held grant write `id` applies: an act of it stands (spec/validity.md §1.6). None for one not held.
    pub fn applies(&self, id: &WriteId) -> Option<bool> {
        self.parts.part(id).filter(|x| !x.1.idle()).map(|_| self.look().applies(id))
    }

    /// Whether taking `id` stands; none for a part that takes nothing.
    pub fn taken(&self, id: &WriteId) -> Option<bool> {
        self.parts.part(id).filter(|x| x.1.takes()).map(|x| self.reading().verdict(taking(x.0)) == Verdict::Stands)
    }

    /// The succession and the thing, where `id` is what that takes there by its date (spec/actors.md §4.2).
    pub fn dated(&self, id: &WriteId) -> Option<(SuccessionId, Tid)> {
        self.parts.part(id)?.1.dated.map(|d| (d.by, d.on))
    }

    /// Whether succession `d.by` of `f` may take `d` by its date with nothing trusted.
    pub(super) fn may_take(&self, d: parts::Dated, f: &ActorId) -> bool {
        let r = &self.open;
        let (up, may) = (|a: Act| r.verdict(a) == Verdict::Stands, |a: Act| r.verdict(a) != Verdict::Falls);
        r.takes_by_date(&self.parts, &judge::Two::new(&up, &may, false, &[]).sure(), f, d)
    }

    /// The last lowering that strikes grant write `id` from after it.
    pub fn cut_by(&self, id: &WriteId) -> Option<CommitId> {
        self.look().cut_by(self.parts.part(id)?.1)
    }

    /// The grant writes of held commit `c`.
    pub(super) fn acts_of(&self, c: &CommitId) -> impl Iterator<Item = (parts::Slot, &Item)> {
        self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).map(|&s| (s, self.parts.it(s))).filter(|(_, it)| !it.idle())
    }

    /// The takings of held commit `c`.
    pub fn takings(&self, c: &CommitId) -> BTreeSet<WriteId> {
        self.acts_of(c).filter(|(_, it)| it.takes()).map(|(_, it)| it.id).collect()
    }

    /// Which of the commits `list` a lowering by whoever has `grant` leaves out (spec/validity.md §1.8): those
    /// whose acts all fell, those that are hidden, and those that would strike it. `leaves`: it is a self-revoke, which what its author left
    /// itself before does not strike.
    /// Invariant: no end that stands in the node's reading is left out where its author has admin there, or the
    /// lowering would fell what its own basis rests on, and the key it makes would not count (spec/commits.md §2).
    pub fn unlisted(&self, list: &BTreeSet<CommitId>, grant: &(ActorId, Tid), leaves: bool) -> BTreeSet<CommitId> {
        let fell = |s, it: &Item| it.acts(s).all(|a| self.reading().verdict(a) == Verdict::Falls) && !(it.leave && self.end_stands(&it.id, Side::Own));
        let mut out: BTreeSet<CommitId> = list.iter().filter(|c| self.acts_of(c).next().is_some() && self.acts_of(c).all(|(s, it)| fell(s, it))).copied().collect();
        out.extend(self.hidden().into_iter().filter(|c| list.contains(c)));
        if !leaves {
            self.against(grant, list, &mut out);
        }
        out
    }

    /// Adds to `out` those of `list` that hold a standing taking on `grant` that would strike the lowering, no
    /// giving after it giving admin.
    fn against(&self, grant: &(ActorId, Tid), list: &BTreeSet<CommitId>, out: &mut BTreeSet<CommitId>) {
        use judge::Sight;
        let own = self.on(Side::Own);
        let mut since: Vec<CommitId> = vec![];
        for (s, it) in own.applied(grant, END) {
            if it.gives() == parts::ADMIN && own.helps(giving(s)) {
                since.clear();
            } else if it.takes() && own.helps(taking(s)) {
                since.push(it.id.0);
            }
        }
        out.extend(since.into_iter().filter(|c| list.contains(c)));
    }

    /// `applies`, read as `side`.
    pub fn applies_as(&self, id: &WriteId, side: Side) -> bool {
        self.on(side).applies(id)
    }

    /// Per held grant write that could have applied, how what it gives and what it takes is read: in the node's own
    /// reading, or with nothing trusted (`open`).
    pub fn verdicts(&self, open: bool) -> BTreeMap<WriteId, [Option<Verdict>; 2]> {
        let r = if open { &self.open } else { self.reading() };
        let of = |&s: &parts::Slot| {
            let it = self.parts.it(s);
            let on = |a: Act| it.acts(s).any(|x| x == a && (a == taking(s) || !it.leave)).then(|| r.verdict(a));
            (it.id, [on(giving(s)), on(taking(s))])
        };
        self.parts.ids.values().filter(|&&s| !self.parts.it(s).idle()).map(of).filter(|x| self.could(&x.0)).collect()
    }

    /// Whether end `id` stands for keys (spec/commits.md §2 Basis), read as `side`: it applies, or is a self-revoke
    /// that falls only for finding nothing to lower.
    pub fn end_stands(&self, id: &WriteId, side: Side) -> bool {
        let l = self.on(side);
        let Some((_, it)) = self.parts.part(id) else { return false };
        // (no lowering of its grant that does not name it)
        let idle = || it.leave && it.well && it.could && l.is_mine_at(it) && !l.struck(it);
        l.applies(id) || idle()
    }

    /// Whether held grant write `id` could have applied (spec/validity.md §1.9).
    pub fn could(&self, id: &WriteId) -> bool {
        self.parts.could(id)
    }

    /// Whether some part of role commit `c`, held or not, could have applied: whether a node takes it
    /// (spec/sync-store.md §3). Else what it lacks: it is judged again once that comes.
    pub fn takes(&self, c: &Commit) -> Result<(), Vec<Lacks>> {
        self.parts.takes(c)
    }

    /// Whether held part `id` makes its commit an end (spec/commits.md §2 Basis): a lowering or a self-revoke.
    pub fn end(&self, id: &WriteId) -> bool {
        self.parts.part(id).is_some_and(|(_, it)| it.takes())
    }

    /// The last part on (actor, target) that applies, before `k` where given: its ID, and the value it writes.
    pub fn last(&self, actor: &ActorId, target: &Tid, k: Option<&Key>) -> Option<(WriteId, Option<Grant>)> {
        self.look().last(&(*actor, *target), k.copied().unwrap_or(END)).map(|it| (it.id, it.value))
    }

    /// The last giving on (actor, target) that stands, before `k` where given: its part and value.
    pub fn last_giving(&self, actor: &ActorId, target: &Tid, k: Option<&Key>) -> Option<(WriteId, Grant)> {
        self.look().last_giving(&(*actor, *target), k.copied().unwrap_or(END)).and_then(|it| Some((it.id, it.value?)))
    }

    /// Whether a self-revoke of (actor, target) applies with no lowering since.
    pub fn unanswered(&self, actor: &ActorId, target: &Tid) -> bool {
        self.look().unanswered(&(*actor, *target))
    }

    /// Whether who had (actor, target) by a grant with may-grant left, may let nobody in now, and no lowering by an admin came after: what
    /// it signs as from before its leave stands until one does (spec/permissions.md §2.5).
    pub fn left_open(&self, actor: &ActorId, target: &Tid) -> bool {
        self.unanswered(actor, target) && !self.values(actor, target, None, Side::Own).iter().any(Grant::lets_grant) && self.history(actor, target).iter().any(|(_, v)| v.iter().any(|g| g.may_grant))
    }

    /// Whom `left_open` says that of on `t`.
    pub fn all_left_open(&self, t: &Tid) -> Vec<ActorId> {
        let of = self.parts.on_thing.of(t).iter().map(|&e| self.parts.ed(e).name.0);
        of.filter(|a| self.left_open(a, t)).collect()
    }

    /// The held deltas whose verdict `ch` may have moved (`Changed`).
    pub fn reached(&self, ch: &Changed) -> BTreeSet<WriteId> {
        self.facts.reached(ch)
    }

    /// The held commits of `actor` on `target`, what a list of a lowering of its grant names (spec/validity.md §1.7).
    pub fn resting(&self, actor: &ActorId, target: &Tid) -> BTreeSet<CommitId> {
        let mut out = self.parts.resting(actor, target);
        out.extend(self.facts.along(&(*actor, *target)));
        // (by which its successions go on taking what they do by their dates: spec/validity.md §1.7)
        out.extend(self.parts.actors.goes_by(actor).into_iter().map(CommitId::from));
        out
    }

    /// Those with a grant write or words alone.
    pub fn acts_resting(&self, actor: &ActorId, target: &Tid) -> BTreeSet<CommitId> {
        self.parts.resting(actor, target)
    }

    /// A held delta's verdict: a point query.
    pub fn content(&self, id: &WriteId) -> Option<Content> {
        self.facts.content(&self.look(), id)
    }

    /// The verdict part `ix` of `c` has as a delta over what is held, read as `side`, whether `c` is held or not
    /// (`None`: no delta).
    pub fn judge_as(&self, c: &Commit, ix: u32, side: Side) -> Option<Content> {
        let on = |ok: &dyn Fn(Option<Content>) -> bool| self.parts(side).iter().all(|v| v.iter().any(|&s| ok(self.facts.judge(&self.on(s), c, ix))));
        let own = self.facts.judge(&self.on(side), c, ix)?;
        let has = |want: Content| on(&|c| c == Some(Content::Valid) || c == Some(want));
        Some(if has(Content::Valid) { Content::Valid } else if has(Content::Copied) { Content::Copied } else if own == Content::Valid { Content::Invalid } else { own })
    }

    /// The roles part `ix` of `c`, a purge request, holds over what is held, whether `c` is held
    /// or not (`None`: no request): the same point query as `request_roles`.
    pub fn judge_request(&self, c: &Commit, ix: u32) -> Option<RequestRoles> {
        self.facts.judge_request(&self.look(), c, ix)
    }

    /// Every held delta's verdict.
    pub fn contents(&self) -> BTreeMap<WriteId, Content> {
        self.facts.ids().into_iter().filter_map(|id| Some((id, self.content(&id)?))).collect()
    }

    /// Commits a valid snapshot carries that no valid held delta of its thing and aspect is: shown
    /// by the snapshot's copy alone (spec/validity.md §2.4 Copies).
    pub fn copies(&self) -> BTreeSet<CommitId> {
        self.facts.copies(&self.look())
    }

    /// The roles a held purge request holds (spec/history.md §2 Holding a role).
    pub fn request_roles(&self, id: &WriteId) -> Option<RequestRoles> {
        self.facts.request_roles(&self.look(), id)
    }

    /// Whether a held delta would be valid if it needed role `r`: for a part of which more is asked than of the whole.
    pub fn valid_at(&self, id: &WriteId, r: Role) -> bool {
        self.facts.valid_at(&self.look(), id, r)
    }

    /// The part's key (spec/validity.md §1.2).
    pub fn key(&self, id: &WriteId) -> Option<Key> {
        self.parts.part(id).map(|x| x.1.key)
    }

    /// What (actor, target) gives after each part on it that applies, in key order: it starts from its record grant,
    /// if one.
    pub fn history(&self, actor: &ActorId, target: &Tid) -> Vec<(Key, Values)> {
        self.look().history(&(*actor, *target))
    }

    /// What (actor, target) gives just before `key` (`None`: in the end), read as `side`.
    pub fn values(&self, actor: &ActorId, target: &Tid, key: Option<&Key>, side: Side) -> Values {
        let of = |s: &Side| self.on(*s).values(&(*actor, *target), key.copied().unwrap_or(END));
        self.parts(side).iter().map(|v| v.iter().map(of).reduce(look::either).unwrap_or_default()).reduce(|a, b| look::both(&a, &b)).unwrap_or_default()
    }

    /// The grants what gives may differ from side to side: those with an undecided act of the open reading on them.
    pub fn unsure(&self) -> BTreeSet<(ActorId, Tid)> {
        self.open.open.iter().map(|&a| self.parts.it(slot(a))).filter(|it| it.dated.is_none()).map(|it| self.parts.ed(it.e).name).collect()
    }

    /// Whether (actor, target) gives `r` just before `key` (`None`: in the end), read as `side`.
    pub fn gives(&self, actor: &ActorId, target: &Tid, r: Role, key: Option<&Key>, side: Side) -> bool {
        self.holds_as(side, |l| l.has(&(*actor, *target), r, key.copied().unwrap_or(END)))
    }

    /// The role (actor, target) gives just before `key` (`None`: in the end), read as `side`.
    pub fn role(&self, actor: &ActorId, target: &Tid, key: Option<&Key>, side: Side) -> Option<Role> {
        [Role::Admin, Role::Write, Role::Read, Role::Sync].into_iter().find(|&r| self.gives(actor, target, r, key, side))
    }

    /// The actors a held grant write on `t` that could have applied gave a role, and its mint admin.
    pub fn ever_granted(&self, t: &Tid) -> BTreeSet<ActorId> {
        self.parts.on_thing.of(t).iter().map(|&e| self.parts.ed(e)).filter(|g| g.record || !g.could.is_empty()).map(|g| g.name.0).collect()
    }

    /// What each grant on `t` gives in the end, those that give nothing left out, read as `side`.
    pub fn grants(&self, t: &Tid, side: Side) -> BTreeMap<ActorId, Values> {
        self.ever_granted(t).into_iter().map(|a| (a, self.values(&a, t, None, side))).filter(|x| !x.1.is_empty()).collect()
    }

    /// The role (actor, target) gives in the end, and the one it gives with may-grant.
    pub fn last_role(&self, actor: &ActorId, target: &Tid) -> (Option<Role>, Option<Role>) {
        self.look().last_role(&(*actor, *target))
    }
}

/// Marks the place of a self-revoke, for what that takes of its author's acts (`Act`).
const LEFT: u32 = 1 << 30;

/// A taking, as trust names it.
fn taking_id(p: &Parts, a: Act) -> WriteId {
    let id = p.it(slot(a)).id;
    if a == taking(slot(a)) { id } else { WriteId(id.0, id.1 | LEFT) }
}
/// The part a taking is of.
fn whole(w: &WriteId) -> WriteId {
    WriteId(w.0, if w.1 >= LEFT * 2 { w.1 } else { w.1 & !LEFT })
}

/// The verdict of taking `w` in `r`; `Falls` for one not held.
fn word(p: &Parts, r: &Reading, w: &WriteId) -> Verdict {
    let act = if *w == whole(w) { taking } else { giving };
    p.part(&whole(w)).map(|x| act(x.0)).filter(|&a| judge::strikes(p, a)).map_or(Verdict::Falls, |a| r.verdict(a))
}
