//! Wire grammar (spec/crdt.md §3.2, §3.3, §8): delta and snapshot types, the header context,
//! and the `Sources`/`Commits` tables that turn stamps and dots into their bare or array forms.
//!
//! Encoding runs the fragment encoder twice: a collecting pass records the sources and each
//! foreign commit's smallest counter, then the real pass. Every encoder (sequences included) goes
//! through `Enc::dot`/`Enc::stamp`, so both passes agree.

use crate::error::Error;
use crate::fragment::Fragment;
use crate::page::{PageSink, PageSource};
use crate::paging::Step;
use crate::stamp::{CounterRange, Dot, Interner, Session, Source, SourceKind, Stamp};
use osis_base::cbor::{Item, List, put_array, put_bytes, put_actor, put_uint};
use osis_base::{ActorId, CommitId, Ts, Time};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Nonce length of a delta (§3).
pub const NONCE_LEN: usize = 16;
/// Largest number of elements in a sequence run (§3.2). Resource bound: a run is one page
/// element, about 36 items per element at most (two position writes, a flag write, a segment,
/// a char), so a run stays far below `MAX_PAGE_ITEMS` (notes/crdt.md, Page items); 0 allows no
/// sequence, infinity an unbounded page.
pub const MAX_RUN: u64 = 1 << 12;

/// What kind of commit carries a delta (§2.4); decides which writes it may carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaKind {
    /// A writer's own writes: own-source stamps only, inside the header range (§2.3).
    Writer,
    /// A snapshot (§8): foreign writes only, no counters.
    Snapshot,
}

/// The commit header facts a delta is read against (§2.4).
#[derive(Clone, Debug)]
pub struct DeltaCtx {
    pub ts: Ts,
    /// Session form: the author's session; commit form: this commit (writers use a placeholder,
    /// `Writer`).
    pub own: Source,
    pub range: CounterRange,
    pub kind: DeltaKind,
}

/// Per `Session` source the snapshot lists (§8: each occurring in its fragment, and each of a
/// commit with a delta on the aspect its writer held), the largest counter up to which the
/// snapshot writer applied all of that source's writes in the aspect, 0 when it applied none
/// contiguously. A source without an entry left no write in the fragment and was no held
/// commit's (`lists`); on the wire every occurring source has an entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frontiers {
    pub sessions: BTreeMap<Session, u64>,
}

impl Frontiers {
    /// Every entry as its source, with its counter.
    pub fn sources(&self) -> impl Iterator<Item = (Source, u64)> + '_ {
        self.sessions.iter().map(|(s, c)| (Source::session(*s), *c))
    }
    /// Whether `src` has an entry: it occurs in the snapshot's fragment, or its writer held a
    /// commit of it on the aspect.
    pub fn lists(&self, src: &Source) -> bool {
        src.as_session().is_some_and(|s| self.sessions.contains_key(&s))
    }
    /// Entries with a counter: tests comparing a snapshot with its decoding, which lists every
    /// source of the fragment.
    #[cfg(any(test, fuzzing))]
    pub fn without_zeros(mut self) -> Frontiers {
        self.sessions.retain(|_, c| *c > 0);
        self
    }
    /// The frontier of `src` (0 when none, or not a `Session` source).
    pub fn of(&self, src: &Source) -> u64 {
        src.as_session().and_then(|s| self.sessions.get(&s).copied()).unwrap_or(0)
    }
    /// Sets the frontier of `src`; false when `src` is not a `Session` source.
    pub fn insert(&mut self, src: &Source, ctr: u64) -> bool {
        src.as_session().is_some_and(|s| self.sessions.insert(s, ctr).is_none())
    }
    /// Keeps the entries of the sources `keep` holds (§8: those a snapshot lists).
    pub fn retain(&mut self, keep: &std::collections::BTreeSet<Source>) {
        self.sessions.retain(|s, _| keep.contains(&Source::session(*s)));
    }
}

/// `[nonce, Sources, Commits, Fragment]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    pub nonce: [u8; NONCE_LEN],
    pub fragment: Fragment,
}

/// `[nonce, Sources, Commits, Fragment, Frontiers, Absorbed, Facts]` (§8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub nonce: [u8; NONCE_LEN],
    pub fragment: Fragment,
    pub frontiers: Frontiers,
    /// Commit-form commits whose writes in this aspect the
    /// writer had applied, with their authors (§8).
    pub absorbed: BTreeMap<CommitId, ActorId>,
    /// The facts of the commits whose stamps the fragment carries (§8 `Facts`).
    pub facts: Facts,
}

/// What a commit's writes are judged by where its header is not held (§8 `Facts`): who may purge
/// them (spec/history.md §8) and whether they are purged on replace (§3). Statements about one
/// commit join (`join`), so a snapshot stating the join of all its writer holds covers each body
/// that made one (spec/history.md §5 Covered).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fact {
    pub by: osis_base::PurgeBy,
    /// The commit's: set exactly under `author_or_admin`, which alone reads it.
    pub author: Option<ActorId>,
    /// Purged on replace (spec/history.md §3).
    pub on_replace: bool,
}

impl Fact {
    /// Purgeable by admins alone, kept when replaced.
    pub const ADMIN: Fact = Fact { by: osis_base::PurgeBy::Admin, author: None, on_replace: false };

    pub fn new(by: osis_base::PurgeBy, author: ActorId, on_replace: bool) -> Fact {
        Fact { by, author: (by == osis_base::PurgeBy::AuthorOrAdmin).then_some(author), on_replace }
    }

    /// Both statements: purged on replace where either says so, purgeable only by whom both let.
    /// A lattice join, so a false statement narrows who may purge and never widens it.
    #[must_use]
    pub fn join(self, o: Fact) -> Fact {
        use osis_base::PurgeBy::Writer;
        let who = match (self.by, o.by) {
            (Writer, _) => o,
            (_, Writer) => self,
            _ if (self.by, self.author) == (o.by, o.author) => self,
            _ => Fact::ADMIN,
        };
        Fact { on_replace: self.on_replace || o.on_replace, ..who }
    }
}

/// A snapshot's facts per carried commit, by its `(ts, source)` (`fact_source`).
pub type Facts = BTreeMap<(Ts, Source), Fact>;

/// The source a carried commit's facts are keyed by: a `Derived` one's origin (§2.1: its writes
/// belong to the commit of the dot it derives from).
pub fn fact_source(src: &Source) -> Source {
    match src.kind() {
        SourceKind::Derived(d) => fact_source(&d.src),
        _ => src.clone(),
    }
}

/// The author of the commit writing as `src`, as a snapshot names it (§8 `Facts`): a session's
/// tid, or the one a commit-form commit's `Absorbed` entry names.
fn author_of(src: &Source, absorbed: &BTreeMap<CommitId, ActorId>) -> Option<ActorId> {
    match src.kind() {
        SourceKind::Session(s) => Some(s.author),
        SourceKind::Commit(id) => absorbed.get(id).copied(),
        SourceKind::Derived(_) => None,
    }
}

/// A non-negative integer.
pub(crate) fn as_uint(v: Item) -> Result<u64, Error> {
    v.as_uint().ok_or(Error::Malformed("expected an unsigned integer"))
}

/// An array's items.
pub(crate) fn as_array(v: Item) -> Result<List, Error> {
    v.as_list().ok_or(Error::Malformed("expected an array"))
}

#[derive(Clone, Debug)]
pub(crate) struct CommitEntry {
    ts: Ts,
    src: Source,
    base: u64,
}

/// Encoder context of one delta or snapshot.
pub struct Enc<'p> {
    ts: Ts,
    own: Source,
    lo: u64,
    collecting: bool,
    sources: Vec<Source>,
    src_idx: HashMap<Source, u64>,
    commits: Vec<CommitEntry>,
    commit_idx: HashMap<(Ts, Source), u64>,
    pages: Option<&'p mut dyn PageSink>,
    /// The state's pages, where it is encoded from a skeleton and its pages (`Paged`).
    pub(crate) walk: Option<Walk<'p>>,
}

/// An `Enc` reading a state's paged collections from its pages (`Paged`): where the walk of the
/// root is, and what serves the pages.
pub(crate) struct Walk<'p> {
    pub(crate) view: crate::page_view::View<'p>,
    pub(crate) track: Track,
}

/// Where a walk of the root is (`stream`): the path through `Step`s from the root, the step the
/// next fragment is reached by, and whether the current position is reached through steps
/// only (anything else, a sequence's content or a `Slots` slot, is not streamed).
pub(crate) struct Track {
    pub(crate) path: Vec<crate::paging::Step>,
    pub(crate) next_step: Option<crate::paging::Step>,
    pub(crate) on: bool,
    level: usize,
}

impl Track {
    pub(crate) fn new() -> Track {
        Track { path: Vec::new(), next_step: None, on: true, level: 0 }
    }
    /// Announces the step the next fragment is reached by.
    pub(crate) fn step(&mut self, s: impl FnOnce() -> crate::paging::Step) {
        if self.on {
            self.next_step = Some(s());
        }
    }

    /// Entering a fragment: the step it is reached by extends the path (any other nesting
    /// leaves the steps-only part). Returns what `leave` restores.
    pub(crate) fn enter(&mut self) -> (bool, bool) {
        let step = self.next_step.take();
        let was = self.on;
        let pushed = match step {
            Some(s) if self.on => {
                self.path.push(s);
                true
            }
            _ => {
                self.on &= self.level == 0;
                false
            }
        };
        self.level += 1;
        (was, pushed)
    }
    pub(crate) fn leave(&mut self, (was, pushed): (bool, bool)) {
        self.level -= 1;
        if pushed {
            self.path.pop();
        }
        self.on = was;
    }
}

impl<'p> Enc<'p> {
    pub(crate) fn new(cx: &DeltaCtx, pages: Option<&'p mut dyn PageSink>) -> Enc<'p> {
        Enc {
            ts: cx.ts,
            own: cx.own.clone(),
            lo: cx.range.lo,
            collecting: true,
            sources: Vec::new(),
            src_idx: HashMap::new(),
            commits: Vec::new(),
            commit_idx: HashMap::new(),
            pages,
            walk: None,
        }
    }

    /// The root walk's tracker, while a state is encoded from its pages.
    pub(crate) fn track(&mut self) -> Option<&mut Track> {
        self.walk.as_mut().map(|w| &mut w.track)
    }

    /// Where the fragment being encoded is a collection kept as pages (`Paged`): its path.
    pub(crate) fn paged_here(&self) -> Option<Vec<Step>> {
        let w = self.walk.as_ref().filter(|w| w.track.on)?;
        w.view.paths.below(&w.track.path).is_some_and(|p| p.here).then(|| w.track.path.clone())
    }

    /// The state the walk reads.
    pub(crate) fn walk_pages(&mut self) -> Result<&mut crate::page_view::View<'p>, Error> {
        match self.walk.as_mut() {
            Some(w) => Ok(&mut w.view),
            None => Err(Error::Mismatch("no pages to walk")),
        }
    }
    /// Announces the step to the fragment encoded next (`Track`).
    pub(crate) fn step(&mut self, s: impl FnOnce() -> crate::paging::Step) {
        if let Some(t) = self.track() {
            t.step(s);
        }
    }
    pub(crate) fn step_done(&mut self) {
        if let Some(t) = self.track() {
            t.next_step = None;
        }
    }

    /// The page sink, reborrowed.
    pub(crate) fn sink(&mut self) -> Option<&mut dyn PageSink> {
        match &mut self.pages {
            Some(p) => Some(&mut **p),
            None => None,
        }
    }

    /// Whether `s` is a stamp of this commit.
    pub(crate) fn is_own(&self, s: &Stamp) -> bool {
        s.ts == self.ts && s.dot.src == self.own
    }

    /// `Ci` of the commit of stamp `s` (a creation's commit, §3.2).
    pub fn commit_of(&mut self, s: &Stamp) -> u64 {
        self.stamp_parts(s).0
    }

    /// True during the collecting pass; outputs are then discarded and no page is written.
    pub fn collecting(&self) -> bool {
        self.collecting
    }

    fn note_source(&mut self, s: &Source) {
        if *s == self.own || self.src_idx.contains_key(s) {
            return;
        }
        if let SourceKind::Derived(d) = s.kind() {
            // the underlying source precedes (§3.2)
            let under = d.src.clone();
            self.note_source(&under);
        }
        self.sources.push(s.clone());
        self.src_idx.insert(s.clone(), self.sources.len() as u64);
    }

    /// Ends the collecting pass and orders the commit table (§3.2: by `Src`, then `ts`).
    pub(crate) fn finish_collecting(&mut self) {
        let idx = |s: &Source| if *s == self.own { 0 } else { self.src_idx.get(s).copied().unwrap_or(u64::MAX) };
        let mut commits = std::mem::take(&mut self.commits);
        commits.sort_by_key(|c| (idx(&c.src), c.ts));
        self.commit_idx = commits.iter().enumerate().map(|(i, c)| ((c.ts, c.src.clone()), i as u64 + 1)).collect();
        self.commits = commits;
        self.collecting = false;
    }

    fn src_index(&self, s: &Source) -> u64 {
        if *s == self.own { 0 } else { self.src_idx.get(s).copied().unwrap_or(0) }
    }

    /// Whether `s` appears in the fragment (after the collecting pass).
    pub(crate) fn has_source(&self, s: &Source) -> bool {
        *s == self.own || self.src_idx.contains_key(s)
    }

    /// The sources that appear in the fragment, own one aside (after the collecting pass).
    pub(crate) fn sources(&self) -> impl Iterator<Item = &Source> + '_ {
        self.sources.iter()
    }

    /// A snapshot's frontier-only sessions (§8), after the collecting pass: each
    /// session `fr` lists that the fragment does not, at the table's end in ascending order.
    pub(crate) fn add_frontier_sessions(&mut self, fr: &Frontiers) {
        for s in fr.sessions.keys() {
            let src = Source::session(*s);
            if !self.has_source(&src) {
                self.sources.push(src.clone());
                self.src_idx.insert(src, self.sources.len() as u64);
            }
        }
    }

    /// A root table (§3.2 `Sources`, `Commits`; §8 `Frontiers`, `Absorbed`, `Facts`) of `n`
    /// entries as written, each by `entry`: plain at or below the page target, else paged like an
    /// element array (§8, spec/wire.md §6), its pages through the sink.
    pub(crate) fn put_table(&mut self, out: &mut Vec<u8>, n: usize, entry: impl Fn(&Enc, usize, &mut Vec<u8>)) -> Result<(), Error> {
        let params = self.sink().map_or_else(crate::page::PageParams::wire, |p| p.params());
        let mut p = crate::codec::Pager::new(false, params);
        for i in 0..n {
            entry(self, i, p.out());
            p.end(self.sink())?;
        }
        p.finish(self.sink(), out)
    }

    /// `Frontiers := [[Src, ctr]*]`: one entry per `Session` source of the table, in table order,
    /// `ctr` 0 for a source `fr` has none for (§8; after the collecting pass).
    pub(crate) fn put_frontiers(&mut self, out: &mut Vec<u8>, fr: &Frontiers) -> Result<(), Error> {
        let sessions: Vec<usize> = self.sources.iter().enumerate().filter(|(_, s)| matches!(s.kind(), SourceKind::Session(_))).map(|(i, _)| i).collect();
        self.put_table(out, sessions.len(), |enc, k, out| {
            let i = sessions.get(k).copied().unwrap_or_default();
            put_array(out, 2);
            put_uint(out, i as u64 + 1);
            put_uint(out, enc.sources.get(i).map_or(0, |s| fr.of(s)));
        })
    }

    /// `Facts := [Fact*]`, `Fact := by | [by, tid]` (§8): one per `Commits` entry, in table
    /// order; a commit `facts` misses gets `Fact::ADMIN`.
    pub(crate) fn put_facts(&mut self, out: &mut Vec<u8>, facts: &Facts, absorbed: &BTreeMap<CommitId, ActorId>) -> Result<(), Error> {
        self.put_table(out, self.commits.len(), |enc, i, out| {
            let Some(c) = enc.commits.get(i) else { return };
            let src = fact_source(&c.src);
            let implied = author_of(&src, absorbed);
            let f = facts.get(&(c.ts, src)).copied().unwrap_or(Fact::ADMIN);
            match f.author.filter(|a| Some(*a) != implied) {
                None => put_uint(out, f.by.to_wire(f.on_replace)),
                Some(a) => {
                    put_array(out, 2);
                    put_uint(out, f.by.to_wire(f.on_replace));
                    put_actor(out, &a);
                }
            }
        })
    }

    /// `Absorbed := [[bytes(32), tid]*]` (§8), ascending by commit ID.
    pub(crate) fn put_absorbed(&mut self, out: &mut Vec<u8>, absorbed: &BTreeMap<CommitId, ActorId>) -> Result<(), Error> {
        let params = self.sink().map_or_else(crate::page::PageParams::wire, |p| p.params());
        let mut p = crate::codec::Pager::new(false, params);
        for (c, a) in absorbed {
            let out = p.out();
            put_array(out, 2);
            put_bytes(out, &c.0);
            put_actor(out, a);
            p.end(self.sink())?;
        }
        p.finish(self.sink(), out)
    }

    /// `Dot := ctr | [Src, ctr]`.
    pub fn dot(&mut self, out: &mut Vec<u8>, d: &Dot) {
        if self.collecting {
            self.note_source(&d.src);
            return put_uint(out, 0);
        }
        if d.src == self.own {
            put_uint(out, d.ctr);
        } else {
            put_array(out, 2);
            put_uint(out, self.src_index(&d.src));
            put_uint(out, d.ctr);
        }
    }

    /// `Anchor := 0 | Dot`; `None` is HEAD.
    pub fn anchor(&mut self, out: &mut Vec<u8>, a: Option<&Dot>) {
        match a {
            None => put_uint(out, 0),
            Some(d) => self.dot(out, d),
        }
    }

    /// `Ci` of stamp `s`, and its counter where it is not the commit's base (the array form).
    fn stamp_parts(&mut self, s: &Stamp) -> (u64, Option<u64>) {
        let own_commit = self.is_own(s);
        if self.collecting {
            self.note_source(&s.dot.src);
            if !own_commit {
                // while collecting, `commit_idx` holds positions in `commits`
                let key = (s.ts, s.dot.src.clone());
                match self.commit_idx.get(&key).and_then(|i| self.commits.get_mut(*i as usize)) {
                    Some(c) => c.base = c.base.min(s.dot.ctr),
                    None => {
                        self.commit_idx.insert(key, self.commits.len() as u64);
                        self.commits.push(CommitEntry { ts: s.ts, src: s.dot.src.clone(), base: s.dot.ctr });
                    }
                }
            }
            return (0, None);
        }
        let (ci, base) = if own_commit {
            (0, self.lo)
        } else {
            let ci = self.commit_idx.get(&(s.ts, s.dot.src.clone())).copied().unwrap_or(0);
            let base = ci.checked_sub(1).and_then(|i| self.commits.get(i as usize)).map_or(0, |c| c.base);
            (ci, base)
        };
        (ci, (s.dot.ctr != base).then_some(s.dot.ctr))
    }

    /// `Stamp := Ci | [Ci, ctr]`.
    pub fn stamp(&mut self, out: &mut Vec<u8>, s: &Stamp) {
        match self.stamp_parts(s) {
            (ci, None) => put_uint(out, ci),
            (ci, Some(ctr)) => {
                put_array(out, 2);
                put_uint(out, ci);
                put_uint(out, ctr);
            }
        }
    }

    /// `Opt(Stamp)`: a reset `R` or presence `W`.
    pub(crate) fn opt_stamp(&mut self, out: &mut Vec<u8>, s: Option<&Stamp>) {
        put_array(out, usize::from(s.is_some()));
        if let Some(s) = s {
            self.stamp(out, s);
        }
    }

    /// `Sources := [Source*]`.
    pub(crate) fn put_sources(&mut self, out: &mut Vec<u8>) -> Result<(), Error> {
        self.put_table(out, self.sources.len(), |enc, i, out| match enc.sources.get(i).map(Source::kind) {
            Some(SourceKind::Session(x)) => put_bytes(out, &x.to_bytes()),
            Some(SourceKind::Commit(c)) => put_bytes(out, &c.0),
            Some(SourceKind::Derived(d)) => {
                put_array(out, 2);
                put_uint(out, enc.src_index(&d.src));
                put_uint(out, d.ctr);
            }
            None => {}
        })
    }

    /// `Commits := [[Src, dwall, logical, base]*]`: `dwall` from the previous entry of the same
    /// `Src` (absolute for its first).
    pub(crate) fn put_commits(&mut self, out: &mut Vec<u8>) -> Result<(), Error> {
        self.put_table(out, self.commits.len(), |enc, i, out| {
            let Some(c) = enc.commits.get(i) else { return };
            let prev = i.checked_sub(1).and_then(|j| enc.commits.get(j)).filter(|p| p.src == c.src).map_or(0, |p| p.ts.wall_ms().0);
            let wall = c.ts.wall_ms().0;
            put_array(out, 4);
            put_uint(out, enc.src_index(&c.src));
            put_uint(out, wall.saturating_sub(prev));
            put_uint(out, c.ts.logical());
            put_uint(out, c.base);
        })
    }

    /// Wire order of dots (`wire_dot_order`).
    pub(crate) fn dot_order(&self, a: &Dot, b: &Dot) -> Ordering {
        wire_dot_order(&self.own, a, b)
    }

    /// The entries of `m` in wire order (§3.3 Order).
    pub fn sorted<'m, T>(&self, m: impl IntoIterator<Item = (&'m Dot, &'m T)>) -> Vec<(&'m Dot, &'m T)> {
        self.sorted_by(m, |d| d)
    }

    /// The entries of `m`, keyed by something holding a dot (`dot`), in wire order (§3.3
    /// Order): by dot, then in `m`'s order.
    pub fn sorted_by<'m, K: Ord, T>(&self, m: impl IntoIterator<Item = (&'m K, &'m T)>, dot: impl Fn(&K) -> &Dot) -> Vec<(&'m K, &'m T)> {
        let mut v: Vec<(&K, &T)> = m.into_iter().collect();
        if matches!(self.own.kind(), SourceKind::Commit(_)) {
            v.sort_by(|a, b| self.dot_order(dot(a.0), dot(b.0)));
        }
        v
    }

    /// Encodes a nested fragment.
    pub fn fragment(&mut self, out: &mut Vec<u8>, f: &Fragment) -> Result<(), Error> {
        crate::codec::encode_fragment(self, out, f)
    }
}

/// Wire order of dots for sorting element, entry and run arrays (§3.3 Order): §2.2 order, except
/// that the delta's own commit-form source sorts below every other commit, since a writer does not
/// know its commit ID while encoding.
fn wire_dot_order(own: &Source, a: &Dot, b: &Dot) -> Ordering {
    let commit = matches!(own.kind(), SourceKind::Commit(_));
    crate::stamp::dot_cmp(a, b, &|x, y| match (x.kind(), y.kind()) {
        (SourceKind::Commit(_), SourceKind::Commit(_)) if commit && x != y && x == own => Ordering::Less,
        (SourceKind::Commit(_), SourceKind::Commit(_)) if commit && x != y && y == own => Ordering::Greater,
        _ => crate::stamp::base_cmp(x, y),
    })
}

/// Decoder context of one delta or snapshot.
pub struct Dec<'a> {
    ts: Ts,
    own: Source,
    range: CounterRange,
    kind: DeltaKind,
    sources: Vec<Source>,
    /// `sources`, while the table is read: each once.
    listed: HashSet<Source>,
    commits: Vec<CommitEntry>,
    interner: &'a mut Interner,
    pub(crate) pages: Option<&'a mut dyn PageSource>,
    /// Blobs of the pages read so far: each at most once.
    pub(crate) links_seen: std::collections::HashSet<osis_base::BlobId>,
    /// Fragment nesting, across pages.
    pub(crate) depth: usize,
    /// While a root is decoded for streaming: where the walk is, and the paged positions
    /// reached through steps, left undecoded (`stream`).
    pub(crate) streaming: Option<(Track, BTreeMap<Vec<crate::paging::Step>, crate::stream::Deferred>)>,
    /// A full check, not a decode-only read of checked bytes: a link tree's walk goes on past a
    /// missing page for the tree rule (`codec::walk_tree`).
    pub(crate) checking: bool,
}

/// A root's tables as a decoder holds them (`Dec::take_tables`).
#[derive(Default)]
pub(crate) struct Tables {
    sources: Vec<Source>,
    commits: Vec<CommitEntry>,
}

impl<'a> Dec<'a> {
    /// Its tables, taken out.
    pub(crate) fn take_tables(&mut self) -> Tables {
        Tables { sources: std::mem::take(&mut self.sources), commits: std::mem::take(&mut self.commits) }
    }

    /// Reads against `t`, the tables of a root decoded before.
    pub(crate) fn put_tables(&mut self, t: Tables) {
        self.sources = t.sources;
        self.commits = t.commits;
    }

    pub(crate) fn new(cx: &DeltaCtx, interner: &'a mut Interner, pages: Option<&'a mut dyn PageSource>) -> Dec<'a> {
        let own = interner.intern(&cx.own);
        Dec { ts: cx.ts, own, range: cx.range, kind: cx.kind, sources: Vec::new(), listed: HashSet::new(), commits: Vec::new(), interner, pages, links_seen: Default::default(), depth: 0, streaming: None, checking: true }
    }

    pub fn kind(&self) -> DeltaKind {
        self.kind
    }
    pub fn range(&self) -> CounterRange {
        self.range
    }
    pub fn own(&self) -> &Source {
        &self.own
    }
    pub fn ts(&self) -> Ts {
        self.ts
    }

    /// Wire order of dots (`wire_dot_order`).
    pub(crate) fn dot_order(&self, a: &Dot, b: &Dot) -> Ordering {
        wire_dot_order(&self.own, a, b)
    }

    /// The table's sources in order (after `codec::root_tables`).
    pub(crate) fn sources(&self) -> impl Iterator<Item = &Source> + '_ {
        self.sources.iter()
    }

    /// Source of `Src` index `i`.
    pub fn source(&self, i: u64) -> Result<Source, Error> {
        if i == 0 {
            return Ok(self.own.clone());
        }
        let i = usize::try_from(i - 1).map_err(|_| Error::Malformed("source index"))?;
        self.sources.get(i).cloned().ok_or(Error::Malformed("source index out of range"))
    }

    pub fn src(&self, v: Item) -> Result<Source, Error> {
        self.source(as_uint(v)?)
    }

    fn counter(v: Item) -> Result<u64, Error> {
        match as_uint(v)? {
            0 => Err(Error::Malformed("counter 0")),
            c => Ok(c),
        }
    }

    /// `Dot := ctr | [Src, ctr]`. In a writer's delta an own-source dot names an element created
    /// here or earlier: its counter is below `hi` (§2.3).
    pub fn dot(&self, v: Item) -> Result<Dot, Error> {
        let d = if v.is_int() {
            Dot::new(self.own.clone(), Self::counter(v)?)
        } else {
            match v.as_list().map(List::tuple) {
                Some(Some([s, c])) => Dot::new(self.src(s)?, Self::counter(c)?),
                _ => return Err(Error::Malformed("dot")),
            }
        };
        if self.kind == DeltaKind::Writer && d.src == self.own && d.ctr >= self.range.hi {
            return Err(Error::Malformed("own dot above the counter range"));
        }
        Ok(d)
    }

    /// `Anchor := 0 | Dot`; `None` is HEAD.
    pub fn anchor(&self, v: Item) -> Result<Option<Dot>, Error> {
        if v.as_uint() == Some(0) { Ok(None) } else { self.dot(v).map(Some) }
    }

    fn commit(&self, ci: u64) -> Result<(Ts, Source, u64), Error> {
        if ci == 0 {
            if self.kind != DeltaKind::Writer {
                return Err(Error::Malformed("own write in a snapshot"));
            }
            return Ok((self.ts, self.own.clone(), self.range.lo));
        }
        let i = usize::try_from(ci - 1).map_err(|_| Error::Malformed("commit index"))?;
        let c = self.commits.get(i).ok_or(Error::Malformed("commit index out of range"))?;
        Ok((c.ts, c.src.clone(), c.base))
    }

    /// `Stamp := Ci | [Ci, ctr]`. In a writer's delta every write stamp is this commit's and
    /// inside `[lo, hi)`.
    pub fn stamp(&self, v: Item) -> Result<Stamp, Error> {
        let s = self.key_stamp(v)?;
        if self.kind == DeltaKind::Writer && (s.ts != self.ts || s.dot.src != self.own) {
            // the commit table names only sibling keys' commits (§3.3)
            return Err(Error::Malformed("foreign stamps in a writer's delta"));
        }
        if self.kind == DeltaKind::Writer && !self.range.contains(s.dot.ctr) {
            return Err(Error::Malformed("own write outside the counter range"));
        }
        Ok(s)
    }

    /// A stamp that names no write of this delta (a position write's sibling key, §5.7): any
    /// commit's, in a writer's delta too.
    pub fn key_stamp(&self, v: Item) -> Result<Stamp, Error> {
        let s = if v.is_int() {
            let (ts, src, base) = self.commit(as_uint(v)?)?;
            Stamp::new(ts, src, base)
        } else {
            match v.as_list().map(List::tuple) {
                Some(Some([ci, c])) => {
                    let (ts, src, _) = self.commit(as_uint(ci)?)?;
                    Stamp::new(ts, src, Self::counter(c)?)
                }
                _ => return Err(Error::Malformed("stamp")),
            }
        };
        Ok(s)
    }

    /// A commit-level write's stamp (§2.3): in a writer's delta the delta stamp `(ts, own, lo)`.
    pub(crate) fn level_stamp(&self, v: Item) -> Result<Stamp, Error> {
        let s = self.stamp(v)?;
        if self.kind == DeltaKind::Writer && s.dot.ctr != self.range.lo {
            return Err(Error::Malformed("commit-level write off the delta stamp"));
        }
        Ok(s)
    }

    /// `Opt(Stamp)` of a commit-level write (`level_stamp`); every `Opt(Stamp)` is one.
    pub(crate) fn opt_level_stamp(&self, v: Item) -> Result<Option<Stamp>, Error> {
        let a = as_array(v)?;
        match a.tuple() {
            _ if a.is_empty() => Ok(None),
            Some([s]) => self.level_stamp(s).map(Some),
            None => Err(Error::Malformed("Opt(Stamp)")),
        }
    }

    /// Reads one `Sources` entry (§3.2), in table order.
    pub(crate) fn add_source(&mut self, s: Item) -> Result<(), Error> {
        let src = match (s.as_bytes(), s.as_list().map(List::tuple)) {
            (Some(b), _) => {
                if let Ok(x) = <[u8; crate::SESSION_LEN]>::try_from(b) {
                    Source::session(Session::from_bytes(&x))
                } else if let Ok(c) = <[u8; 32]>::try_from(b) {
                    Source::commit(CommitId(c))
                } else {
                    return Err(Error::Malformed("source length"));
                }
            }
            (None, Some(Some([i, c]))) => {
                // a Derived source names an earlier entry or own (§3.2)
                let dot = Dot::new(self.src(i)?, Self::counter(c)?);
                Source::derived(dot).ok_or(Error::Malformed("Derived of a Derived source"))?
            }
            _ => return Err(Error::Malformed("source")),
        };
        if src == self.own || !self.listed.insert(src.clone()) {
            return Err(Error::Malformed("repeated source"));
        }
        let src = self.interner.intern(&src);
        self.sources.push(src);
        Ok(())
    }

    /// Reads one `Commits` entry `[Src, dwall, logical, base]` (§3.2), in table order: `Src`
    /// ascending, within one `Src` strictly ascending `ts`, `dwall` from that `Src`'s previous
    /// entry (`last`: the previous entry's `Src`, wall and `ts`).
    pub(crate) fn add_commit(&mut self, e: Item, last: &mut Option<(u64, u64, Ts)>) -> Result<(), Error> {
        let Some([s, dwall, logical, base]) = as_array(e)?.tuple() else { return Err(Error::Malformed("commit entry")) };
        let si = as_uint(s)?;
        let src = self.source(si)?;
        let dwall = as_uint(dwall)?;
        let prev = match *last {
            Some((l, _, _)) if si < l => return Err(Error::Malformed("commit entries out of order")),
            Some((l, w, t)) if si == l => Some((w, t)),
            _ => None,
        };
        let wall = match prev {
            None => dwall,
            Some((w, _)) => w.checked_add(dwall).ok_or(Error::Malformed("commit wall overflow"))?,
        };
        let ts = Ts::make(Time(wall), as_uint(logical)?).ok_or(Error::Malformed("commit ts out of range"))?;
        if prev.is_some_and(|(_, p)| ts <= p) {
            return Err(Error::Malformed("commit entries out of order"));
        }
        if ts == self.ts && src == self.own {
            return Err(Error::Malformed("this commit in the commit table"));
        }
        *last = Some((si, wall, ts));
        self.commits.push(CommitEntry { ts, src, base: Self::counter(base)? });
        Ok(())
    }

    /// `Commits` entries read.
    pub(crate) fn commit_count(&self) -> usize {
        self.commits.len()
    }

    /// Reads the `Facts` entry (§8) of `Commits` entry `k` into `out`. Bad input: one that
    /// states otherwise than another of its commit (a `Derived` source's entry and its origin's).
    pub(crate) fn add_fact(&self, k: usize, f: Item, absorbed: &BTreeMap<CommitId, ActorId>, out: &mut Facts) -> Result<(), Error> {
        let c = self.commits.get(k).ok_or(Error::Malformed("facts not one per commit entry"))?;
        let (by, stated) = match f.as_list().map(List::tuple) {
            Some(Some([by, a])) if a.as_actor().is_some() => (as_uint(by)?, a.as_actor()),
            Some(_) => return Err(Error::Malformed("fact")),
            None => (as_uint(f)?, None),
        };
        let (by, on_replace) = osis_base::PurgeBy::from_wire(by).ok_or(Error::Malformed("fact class"))?;
        let src = fact_source(&c.src);
        let implied = author_of(&src, absorbed);
        if stated.is_some() && (stated == implied || by != osis_base::PurgeBy::AuthorOrAdmin) {
            return Err(Error::Malformed("fact naming an author the tables give or nothing reads"));
        }
        let author = match by {
            osis_base::PurgeBy::AuthorOrAdmin => Some(stated.or(implied).ok_or(Error::Malformed("fact naming no author"))?),
            _ => None,
        };
        let fact = Fact { by, author, on_replace };
        if out.insert((c.ts, src), fact).is_some_and(|f| f != fact) {
            return Err(Error::Malformed("two facts of one commit"));
        }
        Ok(())
    }

    /// Announces the step to the fragment decoded next (`Track`).
    pub(crate) fn step(&mut self, s: impl FnOnce() -> crate::paging::Step) {
        if let Some((t, _)) = self.streaming.as_mut() {
            t.step(s);
        }
    }
    pub(crate) fn step_done(&mut self) {
        if let Some((t, _)) = self.streaming.as_mut() {
            t.next_step = None;
        }
    }

    /// Decodes a nested fragment (no own reset on a register, §3.3).
    pub fn fragment(&mut self, v: Item) -> Result<Fragment, Error> {
        crate::codec::decode_fragment(self, v, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_base::Value;

    fn tid(n: u8) -> ActorId {
        let mut b = [0u8; 32];
        b[31] = n;
        ActorId::from_bytes(b)
    }
    fn sess(n: u8) -> Source {
        Source::session(Session { author: tid(n), nonce: [n; crate::SESSION_NONCE_LEN] })
    }
    /// What `f` writes, as a value.
    fn written(f: impl FnOnce(&mut Vec<u8>)) -> Value {
        let mut b = Vec::new();
        f(&mut b);
        osis_base::decode(&b, &osis_base::Limits::DEFAULT).unwrap()
    }
    /// `f` of `v` read in place.
    fn with<T>(v: &Value, f: impl FnOnce(Item) -> T) -> T {
        let b = osis_base::encode(v);
        f(Item::parse(&b, &osis_base::Limits::DEFAULT).unwrap())
    }
    fn ts(wall: u64, logical: u64) -> Ts {
        Ts::make(Time(wall), logical).unwrap()
    }
    /// `Sources` and `Commits` written as `sources` and `commits` into `dec`.
    fn tables(dec: &mut Dec, sources: &Value, commits: &Value) -> Result<(), Error> {
        let (s, c) = (osis_base::encode(sources), osis_base::encode(commits));
        let (s, c) = (Item::parse(&s, &osis_base::Limits::DEFAULT).unwrap(), Item::parse(&c, &osis_base::Limits::DEFAULT).unwrap());
        crate::codec::root_tables(dec, s, c)
    }

    /// §3.2, §3.3: tables in order of first appearance, commits ordered by `Src` then
    /// `ts` with delta-coded wall times and bases; bare forms where possible; decoding inverts.
    #[test]
    fn tables_round_trip() {
        let own = sess(1);
        let a = sess(9);
        let b = Source::commit(CommitId([7; 32]));
        let d = Source::derived(Dot::new(b.clone(), 2)).unwrap();
        let cx = DeltaCtx { ts: ts(100, 0), own: own.clone(), range: CounterRange::EMPTY, kind: DeltaKind::Snapshot };
        let stamps = [
            Stamp::new(ts(50, 1), a.clone(), 4),
            Stamp::new(ts(50, 1), a.clone(), 6),
            Stamp::new(ts(20, 0), a.clone(), 2),
            Stamp::new(ts(30, 3), own.clone(), 5),
            Stamp::new(ts(40, 0), d.clone(), 1),
        ];
        let dots = [Dot::new(own.clone(), 3), Dot::new(b.clone(), 1)];
        let mut enc = Enc::new(&cx, None);
        for pass in 0..2 {
            let mut out: Vec<Value> = stamps.iter().map(|s| written(|o| enc.stamp(o, s))).collect();
            out.extend(dots.iter().map(|d| written(|o| enc.dot(o, d))));
            if pass == 0 {
                enc.finish_collecting();
                continue;
            }
            // sources: a, then b (underlying of d), then d
            let sources = written(|o| enc.put_sources(o).unwrap());
            assert_eq!(
                sources,
                Value::List(vec![
                    Value::Bytes(Session { author: tid(9), nonce: [9; crate::SESSION_NONCE_LEN] }.to_bytes().to_vec()),
                    Value::Bytes(vec![7; 32]),
                    Value::List(vec![Value::Int(2), Value::Int(2)]),
                ])
            );
            // own source (Src 0) first, then a (20 then 50: dwall 30), then d
            let commits = written(|o| enc.put_commits(o).unwrap());
            let e = |s: i64, w: i64, l: i64, b: i64| Value::List(vec![Value::Int(s), Value::Int(w), Value::Int(l), Value::Int(b)]);
            assert_eq!(commits, Value::List(vec![e(0, 30, 3, 5), e(1, 20, 0, 2), e(1, 30, 1, 4), e(3, 40, 0, 1)]));
            // bare where the counter is the base
            assert_eq!(out[0], Value::Int(3));
            assert_eq!(out[1], Value::List(vec![Value::Int(3), Value::Int(6)]));
            assert_eq!(out[5], Value::Int(3));
            assert_eq!(out[6], Value::List(vec![Value::Int(2), Value::Int(1)]));
            let mut interner = Interner::new();
            let mut dec = Dec::new(&cx, &mut interner, None);
            tables(&mut dec, &sources, &commits).unwrap();
            for (s, v) in stamps.iter().zip(&out) {
                assert_eq!(&with(v, |i| dec.stamp(i)).unwrap(), s);
            }
            for (d, v) in dots.iter().zip(&out[stamps.len()..]) {
                assert_eq!(&with(v, |i| dec.dot(i)).unwrap(), d);
            }
        }
    }

    /// §2.3, §3.3: writer deltas carry own write stamps in `[lo, hi)` and own dots below
    /// `hi`; the commit table serves only sibling keys.
    #[test]
    fn writer_rejections() {
        let own = sess(1);
        let cx = DeltaCtx { ts: ts(100, 0), own, range: CounterRange { lo: 5, hi: 7 }, kind: DeltaKind::Writer };
        let mut interner = Interner::new();
        let mut dec = Dec::new(&cx, &mut interner, None);
        assert_eq!(with(&Value::Int(0), |i| dec.stamp(i)).unwrap().dot.ctr, 5);
        assert_eq!(with(&Value::List(vec![Value::Int(0), Value::Int(6)]), |i| dec.stamp(i)).unwrap().dot.ctr, 6);
        assert!(with(&Value::List(vec![Value::Int(0), Value::Int(7)]), |i| dec.stamp(i)).is_err()); // above hi
        assert!(with(&Value::Int(1), |i| dec.stamp(i)).is_err());
        assert!(with(&Value::Int(2), |i| dec.dot(i)).is_ok());
        assert!(with(&Value::Int(7), |i| dec.dot(i)).is_err());
        assert!(with(&Value::Int(0), |i| dec.dot(i)).is_err());
        let foreign = Value::List(vec![Value::List(vec![Value::Int(0), Value::Int(1), Value::Int(0), Value::Int(1)])]);
        tables(&mut dec, &Value::List(vec![]), &foreign).unwrap();
        assert!(with(&Value::Int(1), |i| dec.stamp(i)).is_err()); // a write of another commit
        assert_eq!(with(&Value::Int(1), |i| dec.key_stamp(i)).unwrap().ts, ts(1, 0));
    }

    /// §3.3 clarification: the own commit-form source sorts below other commits.
    #[test]
    fn own_commit_sorts_first() {
        let own = Source::commit(CommitId([0xff; 32]));
        let other = Source::commit(CommitId([1; 32]));
        let session = sess(1);
        let cx = DeltaCtx { ts: ts(1, 0), own: own.clone(), range: CounterRange { lo: 1, hi: 2 }, kind: DeltaKind::Writer };
        let enc = Enc::new(&cx, None);
        assert_eq!(enc.dot_order(&Dot::new(own.clone(), 1), &Dot::new(other.clone(), 1)), Ordering::Less);
        assert_eq!(enc.dot_order(&Dot::new(other.clone(), 1), &Dot::new(own.clone(), 1)), Ordering::Greater);
        assert_eq!(enc.dot_order(&Dot::new(own.clone(), 2), &Dot::new(own.clone(), 1)), Ordering::Greater, "by counter within it");
        assert_eq!(enc.dot_order(&Dot::new(session, 1), &Dot::new(own, 1)), Ordering::Less);
    }
}
