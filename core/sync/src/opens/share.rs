//! What two nodes share (spec/sync-opens.md §4): what this side names, the statements of it, finding what is
//! shared with a peer of no record, and the shared set computed from the two sides' statements.
//!
//! A key unit goes beside a thing whose grants name its actor, one step, and is no part of finding.

use super::{Conn, Ctx, Due, Member, Moved, Naming, Opens, Sides, Told};
use crate::types::{ConnId, RecordId, SourceClass, Unit, UnitName};
use osis_base::memo::Stamped;
use osis_base::{ActorId, CommitId, Role, Tid};
use osis_engine::sync::By;
use osis_proto::limits::{MAX_UNITS, REPLY_BUDGET};
use osis_proto::{Msg, Named, RecordAt, UnitsKind};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// What this side may name, and the held-set log of it.
#[derive(Clone, Debug)]
pub(super) struct Set {
    naming: Stamped<Unit, Naming>,
    /// The things and actors of `naming`, by address: each as its thing unit or key unit.
    named: BTreeMap<[u8; 32], Unit>,
    /// The units each actor has a role on, and those of the side of each.
    by_actor: BTreeMap<By, BTreeSet<Unit>>,
    by_side: BTreeMap<ActorId, BTreeSet<Unit>>,
    /// The things wanted.
    wants: BTreeSet<Tid>,
    /// The key units.
    open: BTreeSet<Unit>,
    /// The held-set log: each unit's position, and the units by it. Key units have none.
    at: BTreeMap<Unit, u64>,
    log: BTreeMap<u64, Unit>,
    end: u64,
    /// Per actor, the units of things that name it or whose own it is.
    beside: BTreeMap<ActorId, BTreeSet<Unit>>,
    loaded: bool,
}

impl Default for Set {
    fn default() -> Set {
        Set { naming: Stamped::new("opens: naming"), named: BTreeMap::new(), by_actor: BTreeMap::new(), by_side: BTreeMap::new(), wants: BTreeSet::new(), open: BTreeSet::new(), at: BTreeMap::new(), log: BTreeMap::new(), end: 0, beside: BTreeMap::new(), loaded: false }
    }
}

impl Set {
    pub(super) fn end(&self) -> u64 {
        self.end
    }

    /// Reads S's naming, for a judgement that follows it.
    pub(super) fn read(&self, s: &Unit) {
        let _ = self.naming.get(s);
    }

    /// The namings of T's units.
    pub(super) fn on(&self, t: &Tid) -> impl Iterator<Item = &Naming> {
        [Unit::Thing(*t), Unit::Kept(*t)].into_iter().filter_map(|s| self.naming.get(&s))
    }

    /// The thing unit or key unit of what is at `address`.
    pub(super) fn at(&self, address: &[u8; 32]) -> Option<Unit> {
        self.named.get(address).copied()
    }

    /// The unit `name` names, where its thing or actor is known here.
    fn unit(&self, name: &UnitName) -> Option<Unit> {
        let (kind, address) = split(name);
        match (kind, self.at(&address)?) {
            (0, u @ Unit::Thing(_)) | (2, u @ Unit::Keys(_)) => Some(u),
            (1, Unit::Thing(t)) => Some(Unit::Kept(t)),
            _ => None,
        }
    }

    /// Whether T is wanted here: named to every peer, by its thing unit.
    pub(super) fn wanted(&self, t: &Tid) -> bool {
        self.naming.get(&Unit::Thing(*t)).is_some_and(|n| n.class == SourceClass::Wanted)
    }

    /// Whether this node reads T.
    pub(super) fn reads(&self, t: &Tid) -> bool {
        self.naming.get(&Unit::Thing(*t)).is_some_and(|n| n.class == SourceClass::Reader)
    }

    /// Puts S's naming, with its indexes; what it was.
    fn put(&mut self, s: Unit, now: Option<Naming>) -> Option<Naming> {
        let was = match &now {
            Some(n) => self.naming.insert(s, n.clone()),
            None => self.naming.remove(&s),
        };
        fn reindex<K: Ord + Copy>(ix: &mut BTreeMap<K, BTreeSet<Unit>>, s: Unit, was: &Option<Naming>, now: &Option<Naming>, of: impl Fn(&Naming) -> BTreeSet<K>) {
            let [was, now] = [was, now].map(|n| n.as_ref().map(&of).unwrap_or_default());
            was.difference(&now).for_each(|x| drop_from(ix, x, &s));
            for x in now.difference(&was) {
                ix.entry(*x).or_default().insert(s);
            }
        }
        reindex(&mut self.by_actor, s, &was, &now, |n| n.to.keys().copied().collect());
        reindex(&mut self.by_side, s, &was, &now, |n| n.names.iter().chain(n.wanted_as.iter().flatten()).copied().collect());
        reindex(&mut self.beside, s, &was, &now, |n| n.names.union(&n.behind).copied().collect());
        match s {
            Unit::Keys(_) => drop(if now.is_some() { self.open.insert(s) } else { self.open.remove(&s) }),
            Unit::Thing(t) => drop(if now.as_ref().is_some_and(|n| n.class == SourceClass::Wanted) { self.wants.insert(t) } else { self.wants.remove(&t) }),
            Unit::Kept(_) => {}
        }
        let (address, of) = (split(&s.name()).1, s.tid().map_or(s, Unit::Thing));
        if now.is_some() {
            self.named.insert(address, of);
        } else if [Some(of), s.tid().map(Unit::Kept)].iter().flatten().all(|u| self.naming.get(u).is_none()) {
            self.named.remove(&address);
        }
        was
    }

    /// The key units held that go beside S.
    fn open_from(&self, s: &Unit) -> BTreeSet<Unit> {
        beside(self.naming.get(s)).filter(|u| self.open.contains(u)).collect()
    }
}

/// The key units that go beside a unit named as `n`.
fn beside(n: Option<&Naming>) -> impl Iterator<Item = Unit> + '_ {
    n.into_iter().flat_map(|n| n.names.union(&n.behind)).map(|a| Unit::Keys(*a))
}

pub(super) fn drop_from<K: Ord, V: Ord>(ix: &mut BTreeMap<K, BTreeSet<V>>, k: &K, v: &V) {
    if let Some(x) = ix.get_mut(k) {
        x.remove(v);
        if x.is_empty() {
            ix.remove(k);
        }
    }
}

/// A unit's name as its kind byte and address.
pub(super) fn split(n: &UnitName) -> (u8, [u8; 32]) {
    let mut a = [0; 32];
    a.copy_from_slice(&n.0[1..]);
    (n.0[0], a)
}

/// This side's class for S where the two sides are `x`, where it names it (§4 Naming): of a thing of its side alone, the
/// role the grants give the peer's is what S needs, read for a thing unit, sync for a kept one. A wanted thing is named to
/// anyone; a key unit as `open_class` says.
fn named_to(n: Option<&Naming>, s: &Unit, x: &Sides) -> Option<SourceClass> {
    let n = n.filter(|n| s.actor().is_none() && n.of_side(x))?;
    let need = if s.is_kept() { Role::Sync } else { Role::Read };
    match n.class {
        SourceClass::Wanted => Some(n.class),
        _ => (n.role(&x.peer) >= Some(need)).then_some(n.class),
    }
}

/// Whether a unit of S's kind is shared by two sides of these classes (§4 Fitting).
fn fits(s: &Unit, a: SourceClass, b: SourceClass) -> bool {
    use SourceClass::*;
    match s {
        Unit::Thing(_) => matches!((a, b), (Reader, Reader) | (Wanted, Reader) | (Reader, Wanted)),
        Unit::Kept(_) => matches!((a, b), (Reader | Store, Reader | Store | Wanted) | (Wanted, Reader | Store)),
        Unit::Keys(_) => matches!((a, b), (Open, Open)),
    }
}

/// A Units message.
pub(super) struct Page {
    pub kind: UnitsKind,
    pub n: u64,
    pub units: Vec<Named>,
    pub more: bool,
    pub at: Option<RecordAt>,
}

/// A page sent and not answered.
#[derive(Clone, Debug, Default)]
pub(super) struct Sent {
    names: Vec<Named>,
    /// The last of this side's list.
    list_end: bool,
    /// Read answered, what the peer had to state as it ran came before.
    settles: bool,
    /// Read answered, the peer was told up to this position, with these sides.
    ack: Option<Told>,
    /// Read answered, the peer has these things' Shows, sent before it: what gives this side its role, what ended it.
    pub(super) shows: Vec<(Tid, [u8; 32])>,
    ends: Vec<(Tid, BTreeSet<CommitId>)>,
}

/// Finding what the two share: once on a connection, from where it took its record.
#[derive(Clone, Debug)]
enum Find {
    /// Not begun, or not needed. The things the peer said it wants, which it says ahead of its size.
    No(BTreeSet<UnitName>),
    Under(Finding),
    Done,
}

#[derive(Clone, Debug)]
struct Finding {
    /// The units this side could name as it began, with the position then.
    own: Vec<Unit>,
    upto: u64,
    /// The peer's size.
    size: Option<u64>,
    /// The units the peer's list gave so far, whatever they are, and those of them shared.
    listed: u64,
    seen: BTreeSet<Unit>,
    /// The things the peer said it wants.
    wanted: BTreeSet<UnitName>,
}

/// One connection's statements.
#[derive(Clone, Debug)]
pub(super) struct Sharing {
    /// The pages sent and not answered, and how many answers to what it owed came.
    pub(super) pages: VecDeque<Sent>,
    pub(super) answers: u64,
    find: Find,
    /// What is to be judged and stated.
    pub(super) due: BTreeSet<UnitName>,
    /// The two sides at the last statement: where the connection has others, whatever turns on them is due too.
    stated_as: Arc<Sides>,
    /// The page that settles went.
    settled: bool,
}

impl Default for Sharing {
    fn default() -> Sharing {
        Sharing { pages: VecDeque::new(), answers: 0, find: Find::No(BTreeSet::new()), due: BTreeSet::new(), stated_as: Arc::default(), settled: false }
    }
}

impl Sharing {
    pub(super) fn idle(&self) -> bool {
        self.pages.is_empty() && self.due.is_empty()
    }

    /// Whether the peer owes an answer, its size or its list.
    pub(super) fn owed(&self) -> bool {
        !self.pages.is_empty() || matches!(self.find, Find::Under(_))
    }

    /// Whether the peer stated all it had to as the connection ran: it answered the page that settles.
    pub(super) fn heard(&self) -> bool {
        self.settled && !self.pages.iter().any(|p| p.settles)
    }
}

impl Opens {
    // ---- what is read of the two sides ----

    pub(super) fn sides_of(&self, rid: RecordId) -> Option<&Arc<Sides>> {
        match self.on.get(&rid).and_then(|c| self.conns.get(c)) {
            Some(c) => Some(&c.sides),
            None => self.records.get(&rid).map(|r| &r.sides),
        }
    }

    /// This side's class for S toward record `rid`'s peer.
    pub(super) fn own(&self, rid: RecordId, s: &Unit) -> Option<SourceClass> {
        match s {
            Unit::Keys(a) => self.open_class(rid, a).then_some(SourceClass::Open),
            _ => named_to(self.set.naming.get(s), s, self.sides_of(rid)?),
        }
    }

    /// Whether this side names the key unit of `a` to `rid`'s peer (spec/sync-opens.md §4 Naming): beside what it names the peer;
    /// of the two actors shown; and in answer, beside a thing it wants, or one naming the peer's actor whose role it cannot
    /// judge yet.
    ///
    /// Invariant: of an actor no thing of this side names, nobody is told.
    fn open_class(&self, rid: RecordId, a: &ActorId) -> bool {
        let s = Unit::Keys(*a);
        if self.set.naming.get(&s).is_none() {
            return false;
        }
        if self.reaches(rid, a) {
            return true;
        }
        let Some(c) = self.on.get(&rid).and_then(|c| self.conns.get(c)) else { return false };
        let peer = c.peer().map(|p| p.0);
        let theirs = peer == Some(*a);
        if c.own() == Some(*a) || theirs && c.bind.dialer {
            return true;
        }
        let asked = || self.records.get(&rid).is_some_and(|r| r.asks.contains(&s.name()));
        let of_side = |n: &Naming| n.of_side(&c.sides) && n.names.contains(a) && (n.class == SourceClass::Wanted || peer.is_some_and(|p| n.names.contains(&p)));
        (theirs || asked()) && self.set.beside.get(a).into_iter().flatten().filter_map(|u| self.set.naming.get(u)).any(of_side)
    }

    /// Whether this side may name `rid`'s peer, as reader or store, a thing beside which the key unit of `a` goes: a thing's own
    /// actors beside its thing unit alone.
    pub(super) fn reaches(&self, rid: RecordId, a: &ActorId) -> bool {
        let Some(x) = self.sides_of(rid) else { return false };
        self.set.beside.get(a).into_iter().flatten().any(|u| {
            let n = self.set.naming.get(u);
            named_to(n, u, x).is_some_and(|c| c != SourceClass::Wanted) && n.is_some_and(|n| n.names.contains(a) || !u.is_kept())
        })
    }

    /// Whether S, shared with `rid`'s peer, is to count there (`Member::counts`).
    fn to_count(&self, rid: RecordId, s: &Unit) -> bool {
        s.actor().is_none_or(|a| self.reaches(rid, &a))
    }

    /// Whether this side serves `rid`'s peer S, if the two share it (`Member::given`).
    fn to_give(&self, rid: RecordId, s: &Unit) -> bool {
        let role = |t| self.set.naming.get(&Unit::Thing(t)).zip(self.sides_of(rid)).is_some_and(|(n, x)| n.role(&x.peer).is_some());
        s.tid().is_none_or(|t| !self.set.wanted(&t) || role(t))
    }

    /// `to_count` and `to_give`, read again.
    ///
    /// Invariant: what a peer was not given, its place in the log here has passed. So a unit that comes to be given is shared
    /// anew, which has it read from the start.
    fn weigh(&mut self, rid: RecordId, s: Unit, moved: &mut Vec<Moved>) {
        let (counts, given) = (self.to_count(rid, &s), self.to_give(rid, &s));
        let Some(m) = self.records.get_mut(&rid).and_then(|r| r.members.get_mut(&s)) else { return };
        if given && !m.given {
            self.owe(rid, s.tid().map_or(s, Unit::Thing).name());
            return self.set_member(rid, s, None, moved);
        }
        if std::mem::replace(&mut m.given, given) != given {
            self.dirty.entry(rid).or_default().members.insert(s);
        }
        let Some(m) = self.records.get_mut(&rid).and_then(|r| r.members.get_mut(&s)) else { return };
        if std::mem::replace(&mut m.counts, counts) == counts {
            return;
        }
        self.stamps.peers.wrote(&s, true);
        if let Some(src) = self.source(rid) {
            self.stamps.record_members.wrote(&(src, s), true);
            moved.push(Moved::Counts(self.on.get(&rid).copied(), src, s));
        }
    }

    pub(super) fn weigh_all(&mut self, rid: RecordId, moved: &mut Vec<Moved>) {
        // (as the records are read at a start, what this side names is not known yet: `start` weighs them after)
        if !self.set.loaded {
            return;
        }
        let of: Vec<Unit> = self.records.get(&rid).into_iter().flat_map(|r| &r.members).filter(|(s, m)| s.actor().is_some() || m.own == SourceClass::Wanted).map(|x| *x.0).collect();
        of.into_iter().for_each(|s| self.weigh(rid, s, moved));
    }

    /// Whether `conn`'s peer is served S, not only pulled from: where this node wants S's thing, only a peer the
    /// grants give a role as far as it is held here.
    ///
    /// Invariant: a wanted thing is named to every peer and taken from whoever says it holds it, so that the two
    /// share it says nothing of the peer.
    pub fn gives(&self, conn: ConnId, s: &Unit) -> bool {
        let Some(rid) = self.conns.get(&conn).and_then(Conn::rec) else { return false };
        match s {
            Unit::Keys(a) => self.open_class(rid, a),
            Unit::Thing(t) | Unit::Kept(t) => self.shares(rid, t) && self.to_give(rid, s),
        }
    }

    /// Whether what `rid` shares of S stands by the grants held here now.
    pub(super) fn serves(&self, rid: RecordId, s: &Unit) -> bool {
        self.records.get(&rid).is_some_and(|r| r.members.get(s).is_none_or(|m| m.counts)) && self.sides_of(rid).is_some_and(|x| self.serves_as(rid, x, s))
    }

    /// `serves`, were the two sides `x`.
    pub(super) fn serves_as(&self, rid: RecordId, x: &Sides, s: &Unit) -> bool {
        match s {
            Unit::Keys(_) => self.set.naming.get(s).is_some() && self.records.get(&rid).is_some_and(|r| r.members.contains_key(s)),
            // (what is shared of a wanted thing may be its kept unit)
            Unit::Thing(t) | Unit::Kept(t) => named_to(self.set.naming.get(s), s, x).is_some() || named_to(self.set.naming.get(&Unit::Thing(*t)), &Unit::Thing(*t), x) == Some(SourceClass::Wanted),
        }
    }

    pub(super) fn shares(&self, rid: RecordId, t: &Tid) -> bool {
        self.records.get(&rid).is_some_and(|r| r.members.contains_key(&Unit::Thing(*t)) || r.members.contains_key(&Unit::Kept(*t)))
    }

    // ---- what this side may name moved ----

    pub(super) fn set_due(&mut self, ctx: &mut Ctx, due: &Due, moved: &mut Vec<Moved>) {
        let units: Vec<(Unit, Option<Naming>)> = due.units.iter().map(|s| (*s, ctx.holds.naming(s))).collect();
        let noted = units.iter().filter(|(s, _)| s.actor().is_none());
        let first = !std::mem::replace(&mut self.set.loaded, true);
        if first || noted.clone().next().is_some() {
            let keep: BTreeSet<Vec<u8>> = units.iter().filter(|x| x.1.is_some()).map(|x| x.0.to_bytes().to_vec()).collect();
            let wrote = ctx.store.with_tx(|t| {
                if first {
                    for k in t.held_keys()?.into_iter().filter(|k| !keep.contains(k)) {
                        t.held_forget(&k)?;
                    }
                }
                let mut at = Vec::new();
                for (s, n) in noted {
                    at.push((*s, match n {
                        Some(n) => Some(t.held_note(&s.to_bytes(), &n.digest())?),
                        None => t.held_forget(&s.to_bytes()).map(|()| None)?,
                    }));
                }
                Ok((at, t.held_end()?))
            });
            let Some((at, end)) = self.ok(wrote) else { return };
            self.set.end = end;
            for (s, at) in at {
                if let Some(p) = self.set.at.remove(&s) {
                    self.set.log.remove(&p);
                }
                if let Some(p) = at {
                    self.set.at.insert(s, p);
                    self.set.log.insert(p, s);
                }
            }
        }
        for (s, now) in units {
            self.renamed(s, now, moved);
        }
    }

    /// S is named as `now` from here on.
    fn renamed(&mut self, s: Unit, now: Option<Naming>, moved: &mut Vec<Moved>) {
        let was = self.set.put(s, now.clone());
        if was == now {
            return;
        }
        let open: BTreeSet<Unit> = beside(was.as_ref()).chain(beside(now.as_ref())).filter(|u| self.set.open.contains(u)).collect();
        let (name, beside): (UnitName, Vec<UnitName>) = (s.name(), open.iter().map(Unit::name).collect());
        for c in self.conns.values_mut() {
            c.share.due.extend(&beside);
            if s.actor().is_some() || named_to(was.as_ref(), &s, &c.share.stated_as) != named_to(now.as_ref(), &s, &c.sides) {
                c.share.due.insert(name);
            }
        }
        let wants = s.tid().filter(|t| self.set.wanted(t)).map(|t| [Unit::Thing(t), Unit::Kept(t)]);
        for u in open.iter().chain(wants.iter().flatten()) {
            for rid in self.stamps.held.get(u).cloned().unwrap_or_default() {
                self.weigh(rid, *u, moved);
            }
        }
        if s.actor().is_some() && now.is_some() {
            return;
        }
        // what rests on a naming that went or changed its class: a wanted thing's on either of its units
        let wanted = s.tid().filter(|_| was.as_ref().is_some_and(|n| n.class == SourceClass::Wanted) && now.as_ref().is_none_or(|n| n.class != SourceClass::Wanted));
        let on: Vec<Unit> = wanted.map_or(vec![s], |t| vec![Unit::Thing(t), Unit::Kept(t)]);
        for u in on {
            for rid in self.stamps.held.get(&u).cloned().unwrap_or_default() {
                let Some(m) = self.records.get(&rid).and_then(|r| r.members.get(&u)).copied() else { continue };
                if wanted.is_some() && m.own != SourceClass::Wanted {
                    continue;
                }
                let own = now.as_ref().filter(|_| u == s).map(|n| n.class).filter(|c| fits(&u, *c, m.class));
                if own.is_none() {
                    self.owe(rid, s.name());
                }
                self.set_member(rid, u, own.map(|own| (m.class, own)), moved);
            }
        }
        if let Unit::Thing(t) = s {
            self.founds_due.insert(t);
        }
    }

    /// The peer of `rid` is owed a statement of `name` whatever it knows of it: stated once its connection
    /// runs, again until answered.
    pub(super) fn owe(&mut self, rid: RecordId, name: UnitName) {
        if let Some(r) = self.records.get_mut(&rid) {
            r.owing.insert(name);
            self.dirty(rid).owing.insert(name);
        }
        if let Some(c) = self.on.get(&rid).and_then(|c| self.conns.get_mut(c)) {
            c.share.due.insert(name);
        }
    }

    // ---- finding and stating ----

    /// `conn` took its record: states what moved since it was last told, or finds what the two share.
    pub(super) fn begin(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(rid) = self.conns.get(&conn).and_then(Conn::rec) else { return };
        let Some(r) = self.record_on(conn) else { return };
        let finds = r.told.is_none();
        let unheard: Vec<Tid> = r.shown.iter().filter(|x| *x.1 == super::show::UNHEARD).map(|x| *x.0).collect();
        if let Some(c) = self.conns.get_mut(&conn) {
            c.show.refused.extend(unheard);
        }
        self.pass_on(conn, finds);
        // what the peer holds of a key unit whose statement it did not answer is unknown: it is stated anew
        if let Some(r) = self.records.get_mut(&rid) {
            let lost: Vec<UnitName> = r.open.intersection(&r.owing).copied().collect();
            for n in lost {
                r.open.remove(&n);
                self.dirty.entry(rid).or_default().open.insert(n);
            }
        }
        let Some(r) = self.record_on(conn) else { return };
        if let Some((at, told_as)) = &r.told {
            let moved = self.set.log.range(at + 1..).map(|x| x.1.name());
            let share = Sharing { due: moved.chain(r.owing.iter().copied()).collect(), stated_as: told_as.clone(), ..Sharing::default() };
            if let Some(c) = self.conns.get_mut(&conn) {
                c.share = share;
            }
            return self.all_open(conn);
        }
        let (mut anew, mut gone) = (Vec::new(), Vec::new());
        for n in &r.owing {
            match self.set.unit(n).and_then(|s| Some((s, self.own(rid, &s)?))) {
                // the peer may share it still: shared anew at both ends (`state_due`), whoever lists
                Some((s, own)) if !r.members.contains_key(&s) => anew.extend([Named::new(*n, None), Named::new(*n, Some(own))]),
                Some(_) => {}
                // what this side names no more is in no list: the end of a want above all
                None => gone.push(*n),
            }
        }
        for n in self.ends_between(ctx, conn) {
            self.owe(rid, n);
        }
        if let Some(c) = self.conns.get_mut(&conn) {
            c.share.due.extend(gone);
        }
        self.send_pages(ctx, conn, anew, false);
        self.find(ctx, conn);
    }

    /// The units of this side that are in no list as the role there of the peer's ended: with no record, neither end can tell
    /// whether the other heard of it (spec/sync-opens.md §4 Finding).
    fn ends_between(&self, ctx: &mut Ctx, conn: ConnId) -> Vec<UnitName> {
        let Some(x) = self.conns.get(&conn).map(|c| c.sides.clone()) else { return Vec::new() };
        let of = x.peer.keys().map(By::actor).filter(|a| !a.is_public()).filter_map(|a| self.set.by_side.get(a));
        let all: BTreeSet<&Unit> = of.flatten().filter(|s| self.set.naming.get(s).is_some_and(|n| n.of_side(&x) && n.class != SourceClass::Wanted)).collect();
        all.into_iter().filter(|s| s.tid().is_some_and(|t| named_to(self.set.naming.get(s), s, &x).is_none() && !ctx.holds.ended(&t, &x.peer).is_empty())).map(|s| s.name()).collect()
    }

    /// Every key unit that may go on `conn` is judged.
    fn all_open(&mut self, conn: ConnId) {
        let Some(r) = self.record_on(conn) else { return };
        // what the lists left out reaches some too (§4 Finding)
        let open: Vec<UnitName> = r.open.iter().copied().chain(self.set.open.iter().map(Unit::name)).collect();
        if let Some(c) = self.conns.get_mut(&conn) {
            c.share.due.extend(open);
        }
    }

    /// The units this side may name where the sides are `x`, as reader or store.
    fn listable(&self, x: &Sides) -> Vec<Unit> {
        let all: BTreeSet<Unit> = x.peer.keys().filter_map(|a| self.set.by_actor.get(a)).flatten().copied().collect();
        all.into_iter().filter(|s| named_to(self.set.naming.get(s), s, x).is_some_and(|c| c != SourceClass::Wanted)).collect()
    }

    /// Begins finding what the two share, which they did not yet on `conn`: this side's size goes.
    fn find(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some((c, rid)) = self.conns.get(&conn).and_then(|c| Some((c, c.rec()?))) else { return };
        let Find::No(wanted) = &c.share.find else { return };
        let finding = Finding { own: self.listable(&c.sides), upto: self.set.end, size: None, listed: 0, seen: BTreeSet::new(), wanted: wanted.clone() };
        let n = finding.own.len() as u64;
        // wanted things and the actors shown are in no list; stated first, the peer takes none for refused
        let wants: Vec<Named> = self.set.wants.iter().map(|t| Unit::Thing(*t)).chain(c.actors().map(Unit::Keys)).filter_map(|s| Some(Named::new(s.name(), Some(self.own(rid, &s)?)))).collect();
        if let Some(c) = self.conns.get_mut(&conn) {
            (c.share.find, c.share.stated_as) = (Find::Under(finding), c.sides.clone());
        }
        if self.records.get_mut(&rid).is_some_and(|r| r.told.take().is_some()) {
            self.dirty(rid).core = true;
        }
        self.send_pages(ctx, conn, wants, false);
        ctx.wire.push(conn, Msg::Units { kind: UnitsKind::Size, n, units: Vec::new(), more: false, at: None });
    }

    /// The peer's size, which it gives once: of two sides naming as many, the one of the lower challenge lists.
    fn sized(&mut self, ctx: &mut Ctx, conn: ConnId, n: u64) {
        self.find(ctx, conn);
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Find::Under(f @ Finding { size: None, .. }) = &mut c.share.find else { return };
        f.size = Some(n);
        c.share.answers += 1;
        let ours = f.own.len() as u64;
        if ours > n || ours == n && c.bind.higher() {
            return;
        }
        let names = f.own.iter().filter_map(|s| Some(Named::new(s.name(), Some(named_to(self.set.naming.get(s), s, &c.sides)?)))).collect();
        self.send_pages(ctx, conn, names, true);
    }

    /// Sends `names` as this side's list (one page at least) or as names.
    fn send_pages(&mut self, ctx: &mut Ctx, conn: ConnId, names: Vec<Named>, list: bool) {
        let Some(rid) = self.conns.get(&conn).and_then(Conn::rec) else { return };
        let mut pages: Vec<Vec<Named>> = vec![Vec::new()];
        let mut size = 0;
        for n in names {
            size += 48;
            match pages.last_mut() {
                Some(p) if p.len() < MAX_UNITS && size <= REPLY_BUDGET => p.push(n),
                _ => {
                    size = 48;
                    pages.push(vec![n]);
                }
            }
        }
        if !list {
            pages.retain(|p| !p.is_empty());
        }
        let last = pages.len().saturating_sub(1);
        for (i, names) in pages.into_iter().enumerate() {
            for n in &names {
                let Some(r) = self.records.get_mut(&rid) else { return };
                let d = self.dirty.entry(rid).or_default();
                if r.owing.insert(n.unit) {
                    d.owing.insert(n.unit);
                }
                if split(&n.unit).0 == 2 && if n.class.is_some() { r.open.insert(n.unit) } else { r.open.remove(&n.unit) } {
                    d.open.insert(n.unit);
                }
            }
            let kind = if list { UnitsKind::List } else { UnitsKind::Name };
            self.send(ctx, conn, rid, kind, list && i < last, Sent { names, list_end: list && i == last, ..Sent::default() });
        }
    }

    /// A page naming nothing, whose answer says the peer has `shows` and `ends`.
    pub(super) fn send_receipt(&mut self, ctx: &mut Ctx, conn: ConnId, shows: Vec<(Tid, [u8; 32])>, ends: Vec<(Tid, BTreeSet<CommitId>)>) {
        if let Some(rid) = self.conns.get(&conn).and_then(Conn::rec) {
            self.send(ctx, conn, rid, UnitsKind::Name, false, Sent { shows, ends, ..Sent::default() });
        }
    }

    fn send(&mut self, ctx: &mut Ctx, conn: ConnId, rid: RecordId, kind: UnitsKind, more: bool, page: Sent) {
        let at = self.record_write(ctx, rid);
        ctx.wire.push(conn, Msg::Units { kind, n: 0, units: page.names.clone(), more, at });
        if let Some(c) = self.conns.get_mut(&conn) {
            c.share.pages.push_back(page);
        }
    }

    /// States every change of this side's naming on `conn` (§4 Statements), once the two found what they share: what is due is judged by
    /// what this side names now and what the peer was told.
    pub(super) fn state_due(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        if !self.agreed(conn) || self.record_on(conn).is_none_or(|r| r.told.is_none()) {
            return;
        }
        let Some((c, rid)) = self.conns.get_mut(&conn).and_then(|c| c.rec().map(|r| (c, r))) else { return };
        let turned = !Arc::ptr_eq(&c.share.stated_as, &c.sides);
        if c.share.due.is_empty() && c.share.settled && !turned {
            return;
        }
        let mut due = std::mem::take(&mut c.share.due);
        let sides = c.sides.clone();
        let was = std::mem::replace(&mut c.share.stated_as, sides.clone());
        if turned {
            due.extend(c.actors().map(|a| Unit::Keys(a).name()));
            due.extend(self.turned(&was, &sides));
        }
        let (mut gone, mut named) = (Vec::new(), Vec::new());
        for name in due {
            let s = self.set.unit(&name);
            let own = s.and_then(|s| self.own(rid, &s));
            let Some(r) = self.records.get(&rid) else { return };
            let (owing, shared) = (r.owing.contains(&name), s.is_some_and(|s| r.members.contains_key(&s)));
            let open = split(&name).0 == 2;
            let was = if open { r.open.contains(&name) } else { shared };
            if own.is_none() {
                if let Some(s) = s {
                    self.set_member(rid, s, None, moved);
                }
                if was || owing {
                    gone.push(Named::new(name, None));
                    if let (Some(c), Some(t)) = (self.conns.get_mut(&conn), s.and_then(|s| s.tid())) {
                        c.show.ended.insert(t);
                    }
                }
            // Invariant: a key unit this side names only as the peer does, its answer says; stated besides while a statement is
            // out, two sides that stop naming it at once would go on naming it to each other and taking it back
            } else if !(open && was) {
                // Invariant: a unit is shared anew at both ends or at neither, as each end's place in the other's log
                // stands for as long as it is. One not shared here whose last statement was not answered may be
                // shared there still: it ends there first
                if owing && !shared {
                    gone.push(Named::new(name, None));
                }
                named.push(Named::new(name, own));
            }
        }
        // the write that ended a role goes before the statement that its thing is named no more
        self.show_ended(ctx, conn);
        gone.extend(named);
        let settles = self.conns.get_mut(&conn).is_some_and(|c| !std::mem::replace(&mut c.share.settled, true));
        // Invariant (security): the peer states what it has to as it runs, ahead of its answer to this; one that gives
        // none is waited for no longer than it may stall
        match settles && gone.is_empty() {
            true => self.send_receipt(ctx, conn, Vec::new(), Vec::new()),
            false => self.send_pages(ctx, conn, gone, false),
        }
        let ack = (self.set.end, sides);
        match self.conns.get_mut(&conn).and_then(|c| c.share.pages.back_mut()) {
            Some(p) => {
                p.settles |= settles;
                p.ack = Some(ack);
            }
            None => self.told(rid, ack),
        }
    }

    /// The units this side names otherwise to a peer as the two sides went from `was` to `now`, with the key units beside them.
    fn turned(&self, was: &Sides, now: &Sides) -> BTreeSet<UnitName> {
        let moved = |a: &osis_engine::sync::Roles, b: &osis_engine::sync::Roles| a.iter().filter(|(k, r)| b.get(k) != Some(r)).chain(b.iter().filter(|(k, r)| a.get(k) != Some(r))).map(|x| *x.0).collect::<BTreeSet<By>>();
        let (own, peer) = (moved(&was.own, &now.own), moved(&was.peer, &now.peer));
        let of = own.iter().chain(&peer).filter_map(|a| self.set.by_side.get(a.actor())).chain(peer.iter().filter_map(|a| self.set.by_actor.get(a)));
        let units: BTreeSet<&Unit> = of.flatten().filter(|s| { let n = self.set.naming.get(s); named_to(n, s, was) != named_to(n, s, now) }).collect();
        units.into_iter().flat_map(|s| self.set.open_from(s).into_iter().chain([*s])).map(|s| s.name()).collect()
    }

    /// The dialer of a connection that runs without a record, as the listener lacked its actor's keys, asks for one once the
    /// two share a thing by a role of each: the listener has them now. Once by the same keys, whatever it answers.
    pub(super) fn asks_record(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get(&conn).filter(|c| c.bind.dialer && !c.link && c.runs() && c.asked != c.shown && c.of().is_some()) else { return };
        let Some(r) = c.rec().and_then(|r| self.records.get(&r)).filter(|r| !r.kept()) else { return };
        let by_role = |s: &Unit| self.set.naming.get(s).is_some_and(|n| n.gives(&c.sides.own) && n.gives(&c.sides.peer));
        if !r.members.keys().any(by_role) {
            return;
        }
        if let Some(c) = self.conns.get_mut(&conn) {
            c.asked = c.shown.clone();
        }
        self.offer_records(ctx, conn);
    }

    /// The peer was told up to `now`, unless the two are to find what they share first.
    fn told(&mut self, rid: RecordId, now: Told) {
        if let Some(told) = self.records.get_mut(&rid).and_then(|r| r.told.as_mut())
            && *told != now
        {
            *told = now;
            self.dirty(rid).core = true;
        }
    }

    // ---- what the peer states ----

    pub(super) fn units(&mut self, ctx: &mut Ctx, conn: ConnId, p: Page, moved: &mut Vec<Moved>) {
        let Some(rid) = self.conns.get(&conn).and_then(Conn::rec) else { return };
        if let Some(at) = p.at {
            self.peer_gave(rid, at);
        }
        match p.kind {
            UnitsKind::Size => self.sized(ctx, conn, p.n),
            UnitsKind::Answer => self.page_answered(conn, p.units, moved),
            UnitsKind::List | UnitsKind::Name => {
                let list = p.kind == UnitsKind::List;
                let counts = !list || self.conns.get(&conn).is_some_and(|c| matches!(c.share.find, Find::Under(_)));
                let mut answer = Vec::new();
                if counts {
                    let named: BTreeSet<UnitName> = p.units.iter().filter(|n| n.class.is_some()).map(|n| n.unit).collect();
                    for n in &p.units {
                        self.peer_names(conn, rid, n, named.contains(&n.unit), &mut answer, moved);
                    }
                }
                let at = self.record_write(ctx, rid);
                ctx.wire.push(conn, Msg::Units { kind: UnitsKind::Answer, n: 0, units: answer, more: false, at });
                // Invariant: only what the peer owes is progress: names it states unasked, or a list longer than the
                // size it gave, keep nobody waiting on it (spec/sync-streams.md §1 Stall)
                if list && let Some(c) = self.conns.get_mut(&conn) && let Find::Under(f) = &mut c.share.find {
                    f.listed += p.units.len() as u64;
                    if !p.units.is_empty() && f.size.is_some_and(|n| f.listed <= n) {
                        c.share.answers += 1;
                    }
                }
                if list && counts && !p.more {
                    self.found_shared(conn, true, moved);
                }
            }
        }
    }

    /// One unit the peer names, or names no more (`named`: its page names it): what it shares is computed again, and
    /// what this side names of it goes in `answer`.
    fn peer_names(&mut self, conn: ConnId, rid: RecordId, n: &Named, named: bool, answer: &mut Vec<Named>, moved: &mut Vec<Moved>) {
        if n.class == Some(SourceClass::Wanted) && let Some(c) = self.conns.get_mut(&conn) && let Find::No(wanted) | Find::Under(Finding { wanted, .. }) = &mut c.share.find {
            wanted.insert(n.unit);
        }
        self.asks(rid, n.unit, n.class);
        // a thing not held, nor wanted: as it is answered wherever nothing is known of it
        let Some(s) = self.set.unit(&n.unit) else { return };
        // what it shared as wanted ends with any other statement of the thing
        if let Unit::Thing(t) = s && n.class != Some(SourceClass::Wanted) {
            for u in [Unit::Thing(t), Unit::Kept(t)] {
                if self.records.get(&rid).and_then(|r| r.members.get(&u)).is_some_and(|m| m.class == SourceClass::Wanted) {
                    self.set_member(rid, u, None, moved);
                }
            }
        }
        let Some(class) = n.class else {
            // it may have come to hold T, and lack what gives this node its role there
            if let (Some(c), Some(t)) = (self.conns.get_mut(&conn), s.tid().filter(|_| !named)) {
                c.show.refused.insert(t);
            }
            return self.set_member(rid, s, None, moved);
        };
        // the answer names it
        if s.actor().is_some() && self.own(rid, &s).is_some() && self.records.get_mut(&rid).is_some_and(|r| r.open.insert(n.unit)) {
            self.dirty(rid).open.insert(n.unit);
        }
        match self.fitting(rid, s, class) {
            Some((u, own)) => {
                self.set_member(rid, u, Some((class, own)), moved);
                if let Some(Find::Under(f)) = self.conns.get_mut(&conn).map(|c| &mut c.share.find) {
                    f.seen.insert(u);
                }
                let as_wanted = s.tid().filter(|_| own == SourceClass::Wanted).map(Unit::Thing);
                answer.push(Named::new(as_wanted.unwrap_or(u).name(), Some(own)));
            }
            None => {
                self.set_member(rid, s, None, moved);
                let role = |t| self.sides_of(rid).and_then(|x| self.set.naming.get(&Unit::Thing(t))?.role(&x.peer));
                if let Some(t) = s.tid().filter(|t| role(*t) < Some(Role::Read))
                    && let Some(c) = self.conns.get_mut(&conn)
                {
                    c.show.ended.insert(t);
                    self.passes(conn, &t);
                }
            }
        }
    }

    /// The peer states `name` as `class`: kept where it asks for what this node would hold for it alone, or names a
    /// key unit (`open_class`).
    fn asks(&mut self, rid: RecordId, name: UnitName, class: Option<SourceClass>) {
        let open = split(&name).0 == 2;
        let on = match open {
            true => class == Some(SourceClass::Open),
            false => matches!(class, Some(SourceClass::Store | SourceClass::Wanted)),
        };
        let Some(r) = self.records.get_mut(&rid) else { return };
        if !(if on { r.asks.insert(name) } else { r.asks.remove(&name) }) {
            return;
        }
        let address = split(&name).1;
        let any = r.asks.iter().any(|n| split(n).1 == address);
        self.dirty(rid).asks.insert(name);
        match any {
            true => drop(self.askers.entry(address).or_default().insert(rid)),
            false => drop_from(&mut self.askers, &address, &rid),
        }
        match self.set.at(&address) {
            // what this side names of it may turn on it
            Some(Unit::Keys(_)) => {
                if let Some(c) = self.on.get(&rid).and_then(|c| self.conns.get_mut(c)) {
                    c.share.due.insert(name);
                }
            }
            Some(Unit::Thing(t) | Unit::Kept(t)) => {
                self.founds_due.insert(t);
                [Unit::Thing(t), Unit::Kept(t)].iter().for_each(|s| self.stamps.peers.wrote(s, true));
            }
            None => {}
        }
    }

    /// What `rid`'s peer asks for is looked at again: its record is in memory again, or its role may have moved.
    pub(super) fn asked_again(&mut self, rid: RecordId) {
        let asks = self.records.get(&rid).into_iter().flat_map(|r| &r.asks);
        self.founds_due.extend(asks.filter_map(|n| self.set.unit(n)?.tid()).collect::<Vec<_>>());
    }

    /// The unit this side shares with a peer naming `s` as `class`, and its own class there.
    fn fitting(&self, rid: RecordId, s: Unit, class: SourceClass) -> Option<(Unit, SourceClass)> {
        if let Some(t) = s.tid().filter(|t| self.set.wanted(t)) {
            self.own(rid, &Unit::Thing(t))?;
            return fits(&s, SourceClass::Wanted, class).then_some((s, SourceClass::Wanted));
        }
        let kept = s.tid().filter(|_| class == SourceClass::Wanted).map(Unit::Kept);
        [Some(s), kept].into_iter().flatten().find_map(|u| self.own(rid, &u).filter(|own| fits(&u, *own, class)).map(|own| (u, own)))
    }

    /// The answer to the oldest page out.
    fn page_answered(&mut self, conn: ConnId, answer: Vec<Named>, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let (Some(mut page), Some(rid)) = (c.share.pages.pop_front(), c.rec()) else { return };
        c.share.answers += u64::from(page.shows.is_empty() && page.ends.is_empty());
        if page.settles {
            self.stamps.peers.wrote("conns", true);
        }
        let later: BTreeSet<UnitName> = c.share.pages.iter().flat_map(|p| p.names.iter().map(|n| n.unit)).collect();
        let mut said: BTreeMap<[u8; 32], Vec<Named>> = BTreeMap::new();
        for n in answer {
            said.entry(split(&n.unit).1).or_default().push(n);
        }
        for n in &page.names {
            if !later.contains(&n.unit)
                && let Some(r) = self.records.get_mut(&rid)
                && r.owing.remove(&n.unit)
            {
                self.dirty(rid).owing.insert(n.unit);
            }
            let (kind, address) = split(&n.unit);
            let theirs = said.get(&address).map(Vec::as_slice).unwrap_or_default();
            // the answer to one named no more says nothing of what the peer asks for
            if kind < 2 && n.class.is_some() {
                let of = |k: u8| theirs.iter().find(|x| split(&x.unit).0 == k).and_then(|x| x.class);
                let (mut thing, mut kept) = (n.unit, n.unit);
                (thing.0[0], kept.0[0]) = (0, 1);
                self.asks(rid, thing, of(0));
                // a wanted thing is answered by whichever unit of it the peer names, and may be by no other statement
                if kind == 1 || of(1).is_some() {
                    self.asks(rid, kept, of(1));
                }
            }
            let Some(s) = self.set.unit(&n.unit) else { continue };
            if let Some(t) = s.tid().filter(|_| n.class == Some(SourceClass::Wanted)) {
                // the want ended while the answer was on its way: the peer still counts on it
                if !self.set.wanted(&t) && !later.contains(&n.unit) {
                    self.owe(rid, n.unit);
                }
                for u in [Unit::Thing(t), Unit::Kept(t)] {
                    let class = theirs.iter().find(|x| x.unit == u.name()).and_then(|x| x.class);
                    let fit = class.filter(|c| self.set.wanted(&t) && fits(&u, SourceClass::Wanted, *c));
                    self.set_member(rid, u, fit.map(|class| (class, SourceClass::Wanted)), moved);
                }
                continue;
            }
            self.stamps.peers.wrote(&s, true);
            // Invariant: what this side named no more was shared no more as it said so. If it is shared again, the peer
            // named it since, which the answer to the earlier word does not speak of
            if n.class.is_none() {
                continue;
            }
            let class = theirs.iter().find(|x| x.unit == n.unit || kind < 2 && x.class == Some(SourceClass::Wanted)).and_then(|x| x.class);
            let own = self.own(rid, &s);
            let now = own.zip(class).filter(|(o, c)| fits(&s, *o, *c)).map(|(own, class)| (class, own));
            if own.is_some() && now.is_none() && class.is_none()
                && let (Some(c), Some(t)) = (self.conns.get_mut(&conn), s.tid())
            {
                c.show.refused.insert(t);
            }
            if s.tid().is_none_or(|t| !self.set.wanted(&t)) {
                self.set_member(rid, s, now, moved);
            }
        }
        if let Some(ack) = page.ack {
            self.told(rid, ack);
        }
        self.heard_shows(rid, std::mem::take(&mut page.shows));
        self.heard_ends(rid, std::mem::take(&mut page.ends));
        if page.list_end {
            self.found_shared(conn, false, moved);
        }
    }

    /// What the two share is found (`listed`: the peer listed): from here each change alone is stated.
    fn found_shared(&mut self, conn: ConnId, listed: bool, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let (Some(rid), Find::Under(Finding { own, upto, seen, wanted, .. })) = (c.rec(), std::mem::replace(&mut c.share.find, Find::Done)) else { return };
        c.share.answers += 1;
        let as_of = c.share.stated_as.clone();
        if listed {
            for s in own.iter().filter(|s| !seen.contains(s)) {
                // one kept in a blind store its reader may hold only once named to it
                match s.tid().filter(|_| self.set.naming.get(s).is_none_or(|n| n.class != SourceClass::Store)) {
                    None => drop(c.share.due.insert(s.name())),
                    Some(t) => drop(c.show.refused.insert(t)),
                }
            }
        }
        c.share.due.extend(self.set.log.range(upto + 1..).map(|x| x.1.name()));
        // it said all it wants ahead of its size: a want it had before and did not say is over
        let over: Vec<UnitName> = self.records.get(&rid).into_iter().flat_map(|r| &r.asks).filter(|n| split(n).0 == 0 && !wanted.contains(n)).copied().collect();
        over.into_iter().for_each(|n| self.asks(rid, n, None));
        if let Some(r) = self.records.get_mut(&rid) {
            r.told = Some((upto, as_of));
            let stale = |(s, m): &(&Unit, &Member)| listed && s.actor().is_none() && m.own != SourceClass::Wanted && m.class != SourceClass::Wanted && !seen.contains(s);
            let stale: Vec<Unit> = r.members.iter().filter(stale).map(|x| *x.0).collect();
            self.dirty(rid).core = true;
            for s in stale {
                self.set_member(rid, s, None, moved);
            }
        }
        self.stamps.peers.wrote("conns", true);
        self.all_open(conn);
    }

    // ---- the shared set ----

    /// S is shared with record `rid`'s peer, by its class and this side's, or no more.
    pub(super) fn set_member(&mut self, rid: RecordId, s: Unit, now: Option<(SourceClass, SourceClass)>, moved: &mut Vec<Moved>) {
        let conn = self.on.get(&rid).copied();
        let Some(src) = self.source(rid) else { return };
        let (counts, given) = (self.to_count(rid, &s), self.to_give(rid, &s));
        let Some(r) = self.records.get_mut(&rid) else { return };
        if r.members.get(&s).map(|m| (m.class, m.own)) == now {
            return self.weigh(rid, s, moved);
        }
        let was = match now {
            Some((class, own)) => r.members.insert(s, Member { class, own, counts, given }),
            None => r.members.remove(&s),
        };
        #[cfg(debug_assertions)]
        osis_base::trace::note(|| format!("opens: {s:?} on {conn:?}: {was:?} -> {now:?}"));
        self.dirty(rid).members.insert(s);
        self.stamps.record_members.wrote(&(src, s), now.is_some());
        self.stamps.peers.wrote(&s, true);
        if was.is_none() != now.is_none() {
            self.share_index(s, rid, now.is_some());
        } else {
            // its holding rests on this side's class there (`leave`), whether a connection holds the record or none
            self.stamps.sources.wrote_added(&(s, src), true, true);
        }
        if let Unit::Kept(t) = s {
            self.founds_due.insert(t);
        }
        let Some(conn) = conn else {
            if was.is_some() {
                moved.push(Moved::Gone(rid, s));
            }
            // the modules learn it as a connection takes the record
            if let Some(r) = self.records.get_mut(&rid).filter(|_| now.is_some()) {
                r.followed = false;
            }
            return;
        };
        self.stamps.members.wrote(&(conn, s), now.is_some());
        if was.is_some() {
            moved.push(Moved::Left(conn, s, src));
        }
        if now.is_some() {
            moved.push(Moved::Joined(conn, s));
        }
    }

    // ---- kept units at readers ----

    /// Whether this node holds T's kept unit while reading T (spec/sync-set.md §2): for a peer with a role on T
    /// that keeps it in a blind store, or wants T with no role to read it.
    fn founds(&self, t: &Tid) -> bool {
        let (s, u) = (Unit::Kept(*t), Unit::Thing(*t));
        let (kept, thing) = (s.name(), u.name());
        self.set.reads(t) && self.askers.get(&split(&kept).1).into_iter().flatten().any(|rid| {
            let Some((r, role)) = self.records.get(rid).zip(self.sides_of(*rid).and_then(|x| self.set.naming.get(&u).filter(|n| n.of_side(x))?.role(&x.peer))) else { return false };
            r.asks.contains(&kept) || r.asks.contains(&thing) && role < Role::Read
        })
    }

    /// The things whose kept unit this node comes to hold as their reader, or no more, since the last call.
    pub fn founding(&mut self) -> Vec<(Tid, bool)> {
        let due = std::mem::take(&mut self.founds_due);
        due.into_iter().filter_map(|t| {
            let now = self.founds(&t);
            (if now { self.founded.insert(t) } else { self.founded.remove(&t) }).then_some((t, now))
        }).collect()
    }

    /// What founded a kept unit may have gone with a connection or record.
    pub(super) fn found_again(&mut self) {
        self.founds_due.extend(self.founded.iter().copied());
        self.founds_due.extend(self.stamps.held.keys().filter_map(|s| if let Unit::Kept(t) = s { Some(*t) } else { None }));
    }
}
