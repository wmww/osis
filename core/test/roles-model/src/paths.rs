//! The role rules along stated paths, the oracle osis-perm is compared with (spec/permissions.md §1, §2,
//! spec/validity.md §1, §2, spec/history.md §2; notes/write-path.md §1-§3).
//!
//! - **Things and grants.** Keys and things share one namespace; a grant is (actor, target) with a role;
//!   record grants stand at the start. Derived keys are not modelled (a descent of one step is the
//!   direct grant).
//! - **Commits.** One author, a `ts`, the thing written (`on`) and a stated path [A1..Ak]: the commit rests on
//!   its key's grant and the grants joining [author, A1, .., Ak, on], and on no other. A commit of several
//!   grant writes on one target (`World::commit`) is one part per write, consecutive in key order.
//! - **Hops.** Consecutive members are joined by descent (the record grants down the mint chain) where the
//!   first is a mint ancestor of the second and the path does not mark the pair direct
//!   (`World::push_marked`), else by their direct grant. A grant write whose path ends at the holder of the
//!   grant it sets is a leave.
//! - **What stands** is `loops`' to say, of what a node holds and trusts (`View`). `judge` reads content, copies
//!   and purge rights from it.

use crate::{Rng, Role};
use std::collections::{BTreeMap, BTreeSet};

pub type Thing = u8;
pub type Id = usize;
pub type Grant = (Thing, Thing);
pub type Set = crate::idset::IdSet;
pub type Key = (u32, Thing, Id);
pub type Things = BTreeSet<Thing>;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Content,
    Grant {
        holder: Thing,
        role: Role,
        frontier: Set,
        /// The may-grant flag (notes/write-path.md §1 G1): its holder may add holders up to
        /// its role. An admin grant lets its holder grant every role below admin whatever this says.
        may_grant: bool,
    },
    /// `removal` names a part of the removal's commit: an addendum is keyed by commit ID
    /// (spec/validity.md §2.3 Addenda), so it answers every cut that commit makes.
    Addendum { removal: Id, list: Set },
    /// A purge request (spec/history.md §8 Purge; spec/history.md §2): it names
    /// deltas on its thing (`Names`) and drops each it holds a right over (`purges`). Content-class,
    /// judged as a content write along its path.
    Purge { names: Names },
    /// A compaction snapshot of its thing (spec/history.md §5 Covered), carrying the content
    /// commits on it that showed at its writer. Content-class, judged as a content write along its
    /// path. A list or addendum naming it names what it carries (an own cover).
    Cover { carries: Set },
    /// An un-making of its thing G (`actor.0` false, spec/permissions.md §1.5): a closing part
    /// (`World::closes`), as a request destroying G is.
    Close,
    /// A making of its thing (`actor.0` true, spec/permissions.md §1.5): read by `loops` alone,
    /// and only of a thing some making is held of.
    Make,
}

/// What a purge request names on its thing (spec/wire.md §4 field 7, `PurgeItem`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Names {
    /// Every delta stamped before it whose purge author is exactly this thing, each by name.
    Author(Thing),
    /// `[tid, ak]`: every delta stamped before it.
    Aspect,
    /// `[tid, ak, ts, source]`: one delta, stamped before it.
    Commit(Id),
    /// `[tid, created.0]`: the thing's creation (spec/history.md §11 Destruction): every delta on it,
    /// whatever its `ts`, by the `admin` right alone.
    Destroy,
}

/// Who may purge a delta (spec/history.md §2), fixed when it is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PurgeBy {
    Admin,
    AuthorOrAdmin,
    Writer,
}

impl Kind {
    /// A purge request by author.
    pub fn purge(author: Thing) -> Kind {
        Kind::Purge { names: Names::Author(author) }
    }
    /// A grant write setting `holder`'s grant to `role`, listing nothing.
    pub fn set(holder: Thing, role: Role) -> Kind {
        Kind::Grant { holder, role, frontier: Set::new(), may_grant: false }
    }
    /// With the may-grant flag.
    pub fn may_grant(mut self) -> Kind {
        if let Kind::Grant { may_grant, .. } = &mut self {
            *may_grant = true;
        }
        self
    }
    pub fn listing(mut self, f: Set) -> Kind {
        if let Kind::Grant { frontier, .. } = &mut self {
            *frontier = f;
        }
        self
    }
}

#[derive(Clone, Debug)]
pub struct Commit {
    pub author: Thing,
    pub ts: u32,
    pub path: Vec<Thing>,
    pub on: Thing,
    pub kind: Kind,
    /// The signing key that signed it (notes/write-path.md, Keys K2).
    pub key: Thing,
    /// What it rests on: its key hop (key, author), then the grants its stated path uses
    /// (`World::rests`, `World::hops`); empty for bad input.
    rest: Vec<Grant>,
    /// The path names no thing twice.
    well: bool,
    /// A grant write whose path ends at its holder: a self-removal.
    leave: bool,
    /// The purge author: an index into [author, path..] (notes/write-path.md §1).
    pa: usize,
    /// Who may purge its delta (content only).
    pub purge_by: PurgeBy,
    /// A compaction snapshot marked as its writer's own cover (`Rules::own_cover` reads it).
    pub own: bool,
    /// The commit this part belongs to: the ID of its first part (its own for a commit of one
    /// part). A commit's parts are consecutive in key order (`World::commit`).
    cid: Id,
    /// The member pairs its path marks as joined by their direct grant (`World::push_marked`).
    pub direct: Vec<usize>,
}

/// How a holder's close is read (spec/permissions.md §1.5 Close): its un-making or destruction, or its record's
/// `expires`, after which every grant it holds gives nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Close {
    /// The rule: it ends every grant the thing holds, record grants included, for every part stamped after
    /// it, whatever is written on them later.
    #[default]
    Rule,
    /// Control: a close ends no role.
    Off,
    /// Control: a grant write on a closed holder's grant after the close gives again.
    NotFinal,
}

/// `Rules::spec`, or that with one field changed: a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rules {
    pub judging: loops::Judging,
    pub close: Close,
    /// A request holds the author right over a delta only where its own chain ([author, path..]) holds the
    /// delta's purge author (notes/write-path.md §1). False: its path giving write on the thing suffices.
    pub purge_chain: bool,
    /// Variant, proposed: an addendum vouches for a purge request as for content, by a writer holding the
    /// role the class needs. False (spec/history.md §2): none does.
    pub purge_addenda: bool,
    /// Variant: a request holds a role iff its path gives it at its key; no later cut takes the right.
    pub purge_at_key: bool,
    /// A cover marked as its writer's own is also valid, where its path gave write just before it, while a
    /// lowering by its writer at or after it that applies names it, whatever cuts its path later
    /// (spec/validity.md §2.6 Own cover). False: judged as any cover.
    pub own_cover: bool,
}

impl Rules {
    pub const fn spec() -> Rules {
        Rules { judging: loops::Judging::Spec, close: Close::Rule, purge_chain: true, purge_addenda: false, purge_at_key: false, own_cover: true }
    }
}

/// Signing keys share `Thing`'s numbers in a range of their own (notes/write-path.md,
/// Keys): a key is a value, never a thing; it holds a grant on the thing it signs as (its key
/// hop, a grant like any) and nothing is written on it.
pub const KEYS: Thing = 0x80;

/// The key thing `t`'s record holds where it names no mint admin (K1): its key hop stands at
/// admin from the start. Such a thing takes grant writes as any thing (the hand worlds on T).
pub const fn own_key(t: Thing) -> Thing {
    KEYS | t
}

pub const fn is_key(t: Thing) -> bool {
    t >= KEYS
}

/// A frontier naming the commits of `ids` whole.
pub fn list(ids: &[Id]) -> Set {
    ids.iter().copied().collect()
}

#[derive(Clone, Debug, Default)]
pub struct World {
    pub records: Vec<Grant>,
    pub commits: Vec<Commit>,
    /// Each thing's record `expires`: it is destroyed, so closed, there (spec/permissions.md §1.5
    /// Close: a part stamped at or after it is after the close).
    pub expires: BTreeMap<Thing, u32>,
    /// Grant writes of a role in a commit with no list: they only give.
    pub unlisted: BTreeSet<Id>,
}

impl World {
    /// Record grants, each admin.
    pub fn new(records: &[Grant]) -> World {
        World { records: records.to_vec(), commits: vec![], expires: BTreeMap::new(), unlisted: BTreeSet::new() }
    }
    /// A commit signed by its author's own key (`own_key`); its hops are read from its stated path
    /// once, here (`World::rests`).
    pub fn push(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind) -> Id {
        self.push_marked(author, ts, path, on, kind, &[])
    }
    /// A commit signed by key `key` as `author` (notes/write-path.md, Keys K2).
    pub fn push_signed(&mut self, key: Thing, author: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind) -> Id {
        self.put(key, author, ts, path, on, kind, &[])
    }
    /// `push` with the hops `direct` (by index: hop 0 joins the author to the first member after
    /// it) marked direct: joined by their direct grant though the first is a mint ancestor of the
    /// second (spec/permissions.md §1.4 Path, Direct mark; spec/wire.md §4 `marks`). A mark
    /// is allowed only on a hop otherwise read as a descent of two steps or more; on any other
    /// (no record chain between them, a one-step descent whose record grant is the direct grant, a
    /// position past the members) the part applies nowhere, as a member named twice does.
    pub fn push_marked(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind, direct: &[usize]) -> Id {
        self.put(own_key(author), author, ts, path, on, kind, direct)
    }
    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, key: Thing, author: Thing, ts: u32, path: &[Thing], on: Thing, kind: Kind, direct: &[usize]) -> Id {
        assert!(is_key(key) && !is_key(author) && !is_key(on) && !path.iter().any(|&t| is_key(t)), "keys sign; things are signed as, listed and written");
        let mut all = vec![author];
        all.extend(path);
        // a thing acting as itself (signed as the thing written, nothing listed) states no grant:
        // its key hop alone
        let itself = path.is_empty() && on == author;
        // the path's end decides the class: a grant write whose path ends at the holder is a
        // self-removal, as is a write by a key on its own key hop, acting as its thing (K4); any
        // other ends at the thing written
        let own_hop = matches!(&kind, Kind::Grant { holder, .. } if itself && *holder == key);
        let leave = own_hop || matches!(&kind, Kind::Grant { holder, .. } if all.last() == Some(holder));
        if !leave && !itself {
            all.push(on);
        }
        let marks_ok = direct.iter().all(|&k| k + 1 < all.len() && self.joins(all[k], all[k + 1]).len() >= 2);
        // a grant write whose holder is its target is not applied (spec/permissions.md §1.1)
        let to_itself = matches!(&kind, Kind::Grant { holder, .. } if *holder == on);
        let well = all.iter().collect::<BTreeSet<_>>().len() == all.len() && marks_ok && !to_itself;
        // a key lowering its own grant is the holder itself: its path has no hop (it rests on
        // the hop it gives up alone, as a self-removal does)
        let rest = if well && !own_hop { self.path_hops(key, &all, direct) } else { vec![] };
        let i = self.commits.len();
        self.commits.push(Commit { author, key, ts, path: path.to_vec(), on, kind, rest, well, leave, pa: 0, purge_by: PurgeBy::AuthorOrAdmin, own: false, cid: i, direct: direct.to_vec() });
        i
    }
    /// The hops a path of members `all` (author first) signed by `key` rests on: the key hop
    /// (key, author), then each consecutive pair's joining grants, a `direct` one by its direct grant.
    fn path_hops(&self, key: Thing, all: &[Thing], direct: &[usize]) -> Vec<Grant> {
        let joined = all.windows(2).enumerate().flat_map(|(k, p)| if direct.contains(&k) { vec![(p[0], p[1])] } else { self.joins(p[0], p[1]) });
        all.first().map(|&s| (key, s)).into_iter().chain(joined).collect()
    }
    /// One commit of several grant writes on `on` along one path (spec/commits.md §2;
    /// notes/write-path.md W7). Its parts take effect in holder order, but the parts on an
    /// grant the commit's stated path (author, members, `on`) rests on last, whatever the holders'
    /// order: its final hop (a self-removal of its last thing, as in a single-use link redemption),
    /// the record grant a descent ends with, or its key hop (a key removing itself acting as its
    /// thing). Two
    /// parts on one holder's grant are bad input, applying nowhere (the `roles.0` delta's map keys
    /// would repeat: spec/data-model.md deterministic CBOR).
    pub fn commit(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, parts: Vec<Kind>) -> Vec<Id> {
        self.commit_marked(author, ts, path, on, parts, &[])
    }
    /// `commit` with the hops `direct` marked direct (`push_marked`).
    pub fn commit_marked(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, parts: Vec<Kind>, direct: &[usize]) -> Vec<Id> {
        self.commit_signed(own_key(author), author, ts, path, on, parts, direct)
    }
    /// `commit_marked` signed by key `key`.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_signed(&mut self, key: Thing, author: Thing, ts: u32, path: &[Thing], on: Thing, mut parts: Vec<Kind>, direct: &[usize]) -> Vec<Id> {
        // the stated path's members, ending at the thing written (acting as itself, the author)
        let mut all = vec![author];
        all.extend(path);
        if !(path.is_empty() && on == author) {
            all.push(on);
        }
        let own = self.path_hops(key, &all, direct);
        parts.sort_by_key(|k| match k {
            Kind::Grant { holder, .. } => (own.contains(&(*holder, on)), *holder),
            _ => panic!("a commit of several parts carries grant writes"),
        });
        let ids: Vec<Id> = parts.into_iter().map(|k| self.put(key, author, ts, path, on, k, direct)).collect();
        self.group(&ids);
        ids
    }
    /// Makes `ids` (consecutive in key order, as `commit` orders them) one commit.
    pub fn group(&mut self, ids: &[Id]) {
        let cid = ids[0];
        let sets: Vec<Grant> = ids.iter().filter_map(|&i| self.sets(i)).collect();
        let twice = sets.iter().collect::<BTreeSet<_>>().len() < sets.len();
        for &i in ids {
            self.commits[i].cid = cid;
            if twice {
                self.commits[i].well = false;
                self.commits[i].rest.clear();
            }
        }
    }
    /// The commit part `i` belongs to.
    pub fn cid(&self, i: Id) -> Id {
        self.commits[i].cid
    }
    /// The number of parts of commit `cid`.
    pub fn parts(&self, cid: Id) -> usize {
        self.commits.iter().filter(|c| c.cid == cid).count()
    }
    /// The parts of commit `cid`.
    pub fn part_ids(&self, cid: Id) -> impl Iterator<Item = Id> + '_ {
        (0..self.commits.len()).filter(move |&i| self.commits[i].cid == cid)
    }
    /// The mint admin of `t`: the holder of its record grant.
    fn mint_of(&self, t: Thing) -> Option<Thing> {
        self.records.iter().find(|e| e.1 == t).map(|e| e.0)
    }
    /// A grant or key hop standing at the start: a record grant (admin), or the key hop of the
    /// key a thing's record holds, which is the thing's own key where it names no mint admin
    /// (notes/write-path.md, Keys K1; admin).
    pub fn is_record(&self, e: Grant) -> bool {
        self.records.contains(&e) || (e.0 == own_key(e.1) && self.mint_of(e.1).is_none())
    }
    /// Every record grant and record key hop a commit rests on or sets.
    fn record_hops(&self) -> BTreeSet<Grant> {
        let used = (0..self.commits.len()).flat_map(|i| self.rests(i).iter().copied().chain(self.sets(i)));
        self.records.iter().copied().chain(used.filter(|&e| self.is_record(e))).collect()
    }
    /// The grants joining consecutive path members `p`, `q`: by descent (the record grants down the
    /// mint chain) where `p` is a mint ancestor of `q`, else their direct grant.
    fn joins(&self, p: Thing, q: Thing) -> Vec<Grant> {
        let mut down = vec![];
        let mut t = q;
        while let Some(m) = self.mint_of(t) {
            down.push((m, t));
            if m == p {
                down.reverse();
                return down;
            }
            if down.len() > self.records.len() {
                break;
            }
            t = m;
        }
        vec![(p, q)]
    }
    pub fn content(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing) -> Id {
        self.push(author, ts, path, on, Kind::Content)
    }
    /// Content stating `ix` (into [author, path..]) as its purge author.
    pub fn content_as(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, ix: usize) -> Id {
        let i = self.content(author, ts, path, on);
        self.authored(i, ix);
        i
    }
    /// `ix` one past the path names the thing written.
    pub fn authored(&mut self, i: Id, ix: usize) {
        assert!(ix <= self.commits[i].path.len() + 1, "a purge author index past the thing written is bad input");
        self.commits[i].pa = ix;
    }
    /// One content commit as the header states it (notes/path-form.md, One path): ONE path
    /// [A1..Ak] and purge-author index for every thing in `on`. A thing that is the path's last
    /// is written along the path ending at it (its part's path is the stated one less that
    /// thing); every other thing is one hop past the path's end. The index reads into
    /// [author, A1..Ak] for every part, so one naming Ak names, on Ak's own part, the thing
    /// written.
    pub fn stated(&mut self, author: Thing, ts: u32, path: &[Thing], ix: usize, on: &[Thing]) -> Vec<Id> {
        assert!(ix <= path.len(), "a purge author index past the path is bad input");
        on.iter()
            .map(|&t| {
                let own = if path.last() == Some(&t) { &path[..path.len() - 1] } else { path };
                self.content_as(author, ts, own, t, ix)
            })
            .collect()
    }
    /// One content commit in the split form (notes/path-form.md, The split form): each thing in
    /// `parts` with its own path, one purge author `purge_author` for the commit, a member of every
    /// thing's members ([purge_author, A1..Ak, thing]). Its parts are one commit (a list naming it names
    /// them all), each judged along its own path.
    pub fn split(&mut self, author: Thing, ts: u32, purge_author: Thing, parts: &[(&[Thing], Thing)]) -> Vec<Id> {
        let ids: Vec<Id> = parts
            .iter()
            .map(|&(path, on)| {
                let ix = std::iter::once(author).chain(path.iter().copied()).chain([on]).position(|m| m == purge_author);
                self.content_as(author, ts, path, on, ix.expect("the purge author is a member of every thing's path"))
            })
            .collect();
        self.group(&ids);
        ids
    }
    /// A purge request by `purge_author` on `on`, along `path`.
    pub fn purge(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, purge_author: Thing) -> Id {
        self.push(author, ts, path, on, Kind::purge(purge_author))
    }
    /// A purge request naming `names` on `on`, along `path`.
    pub fn request(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, names: Names) -> Id {
        self.push(author, ts, path, on, Kind::Purge { names })
    }
    /// Sets who may purge content `i`.
    pub fn set_purge_by(&mut self, i: Id, r: PurgeBy) {
        self.commits[i].purge_by = r;
    }
    /// Marks cover `i` as its writer's own cover.
    pub fn own_cover(&mut self, i: Id) {
        assert!(matches!(self.commits[i].kind, Kind::Cover { .. }), "only a cover is an own cover");
        self.commits[i].own = true;
    }
    /// [author, path..]: the things a commit acts as.
    pub fn chain(&self, i: Id) -> Vec<Thing> {
        let c = &self.commits[i];
        std::iter::once(c.author).chain(c.path.iter().copied()).collect()
    }
    /// The thing a commit names as its purge author: of [author, path..], or the thing written.
    pub fn purge_author(&self, i: Id) -> Thing {
        self.chain(i).get(self.commits[i].pa).copied().unwrap_or(self.commits[i].on)
    }
    /// A grant write setting `holder`'s grant on `on`, listing `frontier`.
    pub fn grant(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, holder: Thing, role: Role, frontier: &[Id]) -> Id {
        self.push(author, ts, path, on, Kind::set(holder, role).listing(list(frontier)))
    }
    /// `grant` with the may-grant flag.
    pub fn grant_flagged(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, holder: Thing, role: Role, frontier: &[Id]) -> Id {
        self.push(author, ts, path, on, Kind::set(holder, role).may_grant().listing(list(frontier)))
    }
    pub fn addendum(&mut self, author: Thing, ts: u32, path: &[Thing], on: Thing, removal: Id, list: &[Id]) -> Id {
        self.push(author, ts, path, on, Kind::Addendum { removal, list: list.iter().copied().collect() })
    }
    pub fn edit(&mut self, i: Id, f: impl FnOnce(Kind) -> Kind) {
        let k = std::mem::replace(&mut self.commits[i].kind, Kind::Content);
        self.commits[i].kind = f(k);
    }
    pub fn key(&self, i: Id) -> Key {
        (self.commits[i].ts, self.commits[i].author, i)
    }
    /// A content-class commit's position: the start of its `ts`.
    pub fn pos(&self, i: Id) -> Key {
        (self.commits[i].ts, 0, 0)
    }
    /// The grants a commit's stated path uses; none for a path naming a thing twice (bad input).
    pub fn hops(&self, i: Id) -> &[Grant] {
        self.commits[i].rest.get(1..).unwrap_or(&[])
    }
    /// What a commit rests on: its key hop (key, author), then its path's grants (`hops`); none for
    /// bad input and for a key lowering its own grant. A path's role is the minimum over these.
    pub fn rests(&self, i: Id) -> &[Grant] {
        &self.commits[i].rest
    }
    /// The key hop (key, author) a commit is signed by (Keys K3).
    pub fn key_hop(&self, i: Id) -> Grant {
        (self.commits[i].key, self.commits[i].author)
    }
    /// A grant write on a key hop (its holder a key; Keys K3).
    pub fn key_write(&self, i: Id) -> bool {
        matches!(&self.commits[i].kind, Kind::Grant { holder, .. } if is_key(*holder))
    }
    /// A path naming no thing twice (else bad input: the commit applies nowhere).
    pub fn well(&self, i: Id) -> bool {
        self.commits[i].well
    }
    /// A self-removal: a grant write whose stated path ends at the holder of the grant it sets.
    pub fn leave(&self, i: Id) -> bool {
        self.commits[i].leave
    }
    /// A grant write, a making or a closing part (spec/validity.md §1.1).
    pub fn grant_class(&self, i: Id) -> bool {
        matches!(self.commits[i].kind, Kind::Grant { .. } | Kind::Close | Kind::Make | Kind::Purge { names: Names::Destroy })
    }
    /// A closing part (spec/permissions.md §1.5 Close): an un-making of its thing, or a request
    /// destroying it; the thing it closes.
    pub fn closes(&self, i: Id) -> Option<Thing> {
        matches!(self.commits[i].kind, Kind::Close | Kind::Purge { names: Names::Destroy }).then_some(self.commits[i].on)
    }
    /// A making of its thing; the thing it makes an actor.
    pub fn makes(&self, i: Id) -> Option<Thing> {
        (self.commits[i].kind == Kind::Make).then_some(self.commits[i].on)
    }
    /// Whether one of `ids` made `t` an actor before `key`. A thing the world has no making of is one from
    /// the start.
    pub fn made(&self, t: Thing, key: Key, mut ids: impl Iterator<Item = Id>) -> bool {
        ids.any(|i| self.makes(i) == Some(t) && self.key(i) < key) || !(0..self.commits.len()).any(|i| self.makes(i) == Some(t))
    }
    /// The grant a grant write sets.
    pub fn sets(&self, i: Id) -> Option<Grant> {
        match &self.commits[i].kind {
            Kind::Grant { holder, .. } => Some((*holder, self.commits[i].on)),
            _ => None,
        }
    }
    /// A grant write setting its grant to below admin.
    pub fn lowers(&self, i: Id) -> Option<Grant> {
        match &self.commits[i].kind {
            Kind::Grant { holder, role, .. } if *role < Role::Admin => Some((*holder, self.commits[i].on)),
            _ => None,
        }
    }
    /// `r`'s frontier names `j` (spec/validity.md §1.1 Terms: an entry names its commit whole,
    /// every part on every thing).
    pub(crate) fn in_frontier(&self, r: Id, j: Id) -> bool {
        matches!(&self.commits[r].kind, Kind::Grant { frontier, .. } if frontier.iter().any(|&c| self.names(c, j)))
    }
    /// A list entry `c` names commit `j`: it is `j`'s commit, or a cover carrying `j`.
    pub fn names(&self, c: Id, j: Id) -> bool {
        self.cid(c) == self.cid(j) || matches!(&self.commits[c].kind, Kind::Cover { carries } if carries.contains(&j))
    }
    /// The honest frontier of a lowering of `grant`: every commit resting on it (through it, or a
    /// self-removal of it) that `received`.
    pub fn through(&self, grant: Grant, received: impl Fn(Id) -> bool) -> Vec<Id> {
        (0..self.commits.len()).filter(|&i| received(i) && (self.rests(i).contains(&grant) || (self.leave(i) && self.sets(i) == Some(grant)))).collect()
    }
}

/// What a node judges from: the commits it holds and its trust set (whoever holds a lowering
/// reads its whole list).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct View {
    pub held: Set,
    pub trust: Set,
}

impl View {
    pub fn all(w: &World) -> View {
        View { held: (0..w.commits.len()).collect(), trust: Set::new() }
    }
    pub fn trusting(mut self, t: &[Id]) -> View {
        self.trust = t.iter().copied().collect();
        self
    }
    pub fn without(mut self, drop: &[Id]) -> View {
        for i in drop {
            self.held.remove(i);
        }
        self
    }
}

/// A node's reading of what it holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// The grant-class parts that stand, by what they give or by what they take.
    pub applied: Set,
    /// Valid content-class commits.
    pub valid: Set,
    /// Held content a valid purge request holding the right over it names.
    pub purged: Set,
    /// Each held purge request's right (`right_of`).
    pub rights: BTreeMap<Id, Right>,
    /// Writes shown only by a valid cover's copy.
    pub copied: Set,
    /// Each grant's role in the end, the key hops' apart.
    pub roles: BTreeMap<Grant, Role>,
    pub keys: BTreeMap<Grant, Role>,
}

impl Reading {
    pub fn role(&self, holder: Thing, target: Thing) -> Role {
        self.roles.get(&(holder, target)).copied().unwrap_or(Role::None)
    }
    /// A commit shows: valid content, or a grant-class part that stands.
    pub fn shows(&self, i: Id) -> bool {
        self.valid.contains(&i) || self.applied.contains(&i) || self.copied.contains(&i)
    }
}

/// The highest role a value lets its holder grant by may-grant, as a hop of a path (G1): every
/// role at admin, its role where it carries the flag, else none.
pub fn grantable(role: Role, flag: bool) -> Role {
    if role == Role::Admin || flag { role } else { Role::None }
}

/// What a write needs of one grant of its path: a role there, or (a may-grant grant) that role
/// with the flag there (G1).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Need {
    Role(Role),
    Flag(Role),
    /// A leave's need at the grant it lowers: more than its own value gives (a role, or what it lets
    /// grant, above).
    Above(Role, Role),
}

impl Need {
    /// Met by a grant giving `role` and letting its holder grant `grants` (`grantable`).
    fn met(self, role: Role, grants: Role) -> bool {
        match self {
            Need::Role(r) => role >= r,
            Need::Flag(r) => grants >= r,
            Need::Above(r, g) => role > r || grants > g,
        }
    }
}

/// A grant write giving a role (no leave): one a flag along its path can be enough for (G2), with its role.
pub fn flag_grant(w: &World, i: Id) -> Option<Role> {
    match &w.commits[i].kind {
        Kind::Grant { role, .. } if !w.leave(i) && *role > Role::None => Some(*role),
        _ => None,
    }
}

/// What write `i` needs of grant `e`: admin on each hop, or, judged by the flag (`by_flag`), its role
/// with the flag; of the grant a leave lowers, more than it leaves.
fn need(w: &World, i: Id, e: Grant, by_flag: bool) -> Need {
    if let (true, Kind::Grant { role, may_grant, .. }) = (w.leave(i) && w.sets(i) == Some(e) && !w.rests(i).contains(&e), &w.commits[i].kind) {
        return Need::Above(*role, grantable(*role, *may_grant));
    }
    match flag_grant(w, i).filter(|_| by_flag) {
        Some(r) => Need::Flag(r),
        None => Need::Role(Role::Admin),
    }
}

/// The held grant-class parts in key order.
fn order(w: &World, held: &Set) -> Vec<Id> {
    let mut o: Vec<Id> = held.iter().copied().filter(|&i| w.grant_class(i)).collect();
    o.sort_by_key(|&i| w.key(i));
    o
}

/// A node's reading: a function of what it holds and its trust set.
pub fn judge(w: &World, rules: &Rules, v: &View) -> Reading {
    let st = loops::standing(w, rules, v);
    let valid = content(w, rules, v, &st);
    let carried = |&c: &Id| match &w.commits[c].kind {
        Kind::Cover { carries } => carries.clone(),
        _ => Set::new(),
    };
    let copied: Set = valid.iter().flat_map(carried).filter(|j| !valid.contains(j)).collect();
    let rights: BTreeMap<Id, Right> = v.held.iter().filter(|&&q| matches!(w.commits[q].kind, Kind::Purge { .. })).map(|&q| (q, right_of(w, rules, &st, &valid, q))).collect();
    let purged = purges(w, rules, v, &rights, &copied);
    let (keys, roles): (BTreeMap<Grant, Role>, BTreeMap<Grant, Role>) = st.finals.iter().map(|(&e, &r)| (e, r)).partition(|(e, _)| is_key(e.0));
    Reading { applied: st.applied, valid, purged, rights, copied, roles, keys: keys.into_iter().filter(|(_, r)| *r > Role::None).collect() }
}

/// Whether a part along `hops` at `pos` is valid by re-grant for `r` (spec/validity.md §2.5): every grant
/// gives `r` in the end, and the part is ordered after the first standing write giving it, on each.
fn regranted(st: &loops::Standing, hops: &[Grant], pos: Key, r: Role) -> bool {
    hops.iter().all(|e| st.finals.get(e).is_some_and(|x| *x >= r) && st.first(*e, r).is_some_and(|k| k == (0, 0, 0) || pos > k))
}

/// Whether addendum `a` answers removal `r` for part `i`: on the same thing, by another author, against `r`,
/// naming `i`.
fn vouches(w: &World, a: Id, r: Id, i: Id) -> bool {
    let (c, d) = (&w.commits[a], &w.commits[i]);
    matches!(&c.kind, Kind::Addendum { removal, list } if c.on == d.on && c.author != d.author && w.cid(r) == w.cid(*removal) && w.pos(i) < w.key(r) && w.key(r) < w.pos(a) && list.iter().any(|&x| w.names(x, i)))
}

/// The valid content-class commits. Addenda are judged first, as no addendum vouches for one
/// (spec/validity.md §2.3); those whose path gives write then vouch for plain content.
fn content(w: &World, rules: &Rules, v: &View, st: &loops::Standing) -> Set {
    let judged = |vouching: &Set| -> Set {
        v.held.iter().copied().filter(|&i| !w.grant_class(i) && w.well(i)).filter(|&i| {
            let (hops, pos) = (w.rests(i), w.pos(i));
            // an own cover stands while a lowering by its writer naming it applies (spec/validity.md §2.6)
            let lowering = |l: &Id| w.lowers(*l).is_some() && !w.leave(*l) && st.word.contains(l) && w.commits[*l].author == w.commits[i].author && w.key(*l) >= pos && w.in_frontier(*l, i);
            if rules.own_cover && w.commits[i].own && hops.iter().all(|&e| st.role(w, e, pos) >= Role::Write) && st.applied.iter().any(lowering) {
                return true;
            }
            let plain = matches!(w.commits[i].kind, Kind::Content);
            let named = |r: Id| w.in_frontier(r, i) || plain && vouching.iter().any(|&a| vouches(w, a, r, i));
            loops::upheld(w, st, hops, pos, Role::Write, &named) || regranted(st, hops, pos, Role::Write)
        }).collect()
    };
    let gives = |a: &Id| matches!(w.commits[*a].kind, Kind::Addendum { .. }) && w.rests(*a).iter().all(|&e| st.role(w, e, w.pos(*a)) >= Role::Write);
    let vouching = judged(&Set::new()).iter().copied().filter(gives).collect();
    judged(&vouching)
}

/// The content the held purge requests hold a right over (spec/history.md §2), of commits held and of those a
/// valid cover shows (§8 Purge, Without the header).
fn purges(w: &World, rules: &Rules, v: &View, rights: &BTreeMap<Id, Right>, copied: &Set) -> Set {
    let cands: Set = v.held.iter().chain(copied).copied().filter(|&d| matches!(w.commits[d].kind, Kind::Content)).collect();
    let mut out = Set::new();
    for (&q, right) in rights {
        let Kind::Purge { names } = w.commits[q].kind else { continue };
        let named = |d: Id| {
            let before = w.commits[d].ts < w.commits[q].ts;
            w.commits[d].on == w.commits[q].on
                && match names {
                    Names::Author(a) => before && w.purge_author(d) == a,
                    Names::Aspect => before,
                    Names::Commit(j) => before && w.cid(j) == w.cid(d),
                    Names::Destroy => true,
                }
        };
        out.extend(cands.iter().copied().filter(|&d| named(d) && right.over(w, rules, q, d)));
    }
    out
}

/// The roles a content-class part holds as a purge request (spec/history.md §2 Holding a
/// role), each judged at its key along its path (`holds`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Right {
    pub admin: bool,
    pub write: bool,
}

impl Right {
    /// Whether part `q`, holding these roles, holds a right over delta `d` (spec/history.md §2
    /// Who may purge): `admin` over any; `write` over one purgeable by `writer`, or by
    /// `author_or_admin` where `q`'s chain holds `d`'s purge author.
    fn over(self, w: &World, rules: &Rules, q: Id, d: Id) -> bool {
        let on_chain = || !rules.purge_chain || w.chain(q).contains(&w.purge_author(d));
        self.admin
            || (self.write
                && match w.commits[d].purge_by {
                    PurgeBy::Admin => false,
                    PurgeBy::AuthorOrAdmin => on_chain(),
                    PurgeBy::Writer => true,
                })
    }
}

/// `Right` of part `q`: a destruction holds the `admin` right alone (`created.0` is purgeable by
/// admin), where it stands as a closing part (spec/history.md §11 Destruction).
fn right_of(w: &World, rules: &Rules, st: &loops::Standing, valid: &Set, q: Id) -> Right {
    if w.closes(q).is_some() {
        return Right { admin: st.applied.contains(&q), write: false };
    }
    Right { admin: holds(w, rules, st, valid, q, Role::Admin), write: holds(w, rules, st, valid, q, Role::Write) }
}

/// Whether request `q` holds role `r` on its thing (spec/history.md §2: exactly when a
/// delta of it needing `r`, along its path, at its key would be valid, spec/validity.md §2.1).
fn holds(w: &World, rules: &Rules, st: &loops::Standing, valid: &Set, q: Id, r: Role) -> bool {
    let (hops, pos) = (w.rests(q), w.pos(q));
    if !w.well(q) {
        return false;
    }
    let gives = |i: Id| w.rests(i).iter().all(|&e| st.role(w, e, w.pos(i)) >= r);
    if rules.purge_at_key {
        return gives(q);
    }
    let named = |x: Id| w.in_frontier(x, q) || (rules.purge_addenda && valid.iter().any(|&a| vouches(w, a, x, q) && gives(a)));
    loops::upheld(w, st, hops, pos, r, &named) || regranted(st, hops, pos, r)
}

/// The evidence closure of `unit` over `avail` (spec/validity.md §3 Evidence of a commit): the
/// commits in `unit`, the other parts of a held commit on the same thing (a part on another thing
/// is that thing's unit's, with its own path: notes/path-form.md), every available grant write on
/// a grant a held part rests on or one of its grant writes sets.
pub fn evidence(w: &World, unit: &Set, avail: &Set) -> Set {
    let mut s = unit.clone();
    // the grants and (commit, thing) units of what is in so far, grown by what each round adds
    let (mut grants, mut cids): (BTreeSet<Grant>, BTreeSet<(Id, Thing)>) = Default::default();
    let mut more: Vec<Id> = s.iter().copied().collect();
    while !more.is_empty() {
        for &i in &more {
            grants.extend(w.rests(i).iter().copied().chain(w.sets(i)));
            cids.insert((w.cid(i), w.commits[i].on));
        }
        more = avail
            .iter()
            .copied()
            .filter(|i| !s.contains(i))
            .filter(|&i| cids.contains(&(w.cid(i), w.commits[i].on)) || w.sets(i).is_some_and(|e| grants.contains(&e)))
            .collect();
        s.extend(&more);
    }
    s
}

mod close;
pub mod loops;
mod purge;
mod tiny;
pub mod vouch;
pub use close::{close_check, close_run_from, close_world, CStats, CWorld};
pub use purge::*;
pub use tiny::*;
