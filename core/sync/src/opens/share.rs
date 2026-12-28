//! What two nodes share (spec/sync-opens.md §4): what this side names, the statements of it, finding what is
//! shared with a peer of no record, and the shared set computed from the two sides' statements.
//!
//! A key unit goes beside a thing whose grants name its actor, one step, and is no part of finding.

use super::{Ctx, Due, Member, Moved, Naming, Opens, Sides};
use crate::types::{ConnId, RecordId, SourceClass, Unit, UnitName};
use osis_base::memo::Stamped;
use osis_base::{Role, Tid};
use osis_engine::sync::By;
use osis_blob::UnitKind;
use osis_proto::limits::{MAX_UNITS, REPLY_BUDGET};
use osis_proto::{Msg, Named, RecordAt, UnitsKind};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// What this side may name, and the held-set log of it.
#[derive(Clone, Debug)]
pub(super) struct Set {
    naming: Stamped<Unit, Naming>,
    /// The things of `naming`, by address.
    things: BTreeMap<[u8; 32], Tid>,
    /// The units each actor has a role on, and those of the side of each.
    by_actor: BTreeMap<By, BTreeSet<Unit>>,
    by_side: BTreeMap<Tid, BTreeSet<Unit>>,
    /// The things wanted.
    wants: BTreeSet<Tid>,
    /// The key units.
    open: BTreeSet<Unit>,
    /// The held-set log: each unit's position, and the units by it. Key units have none.
    at: BTreeMap<Unit, u64>,
    log: BTreeMap<u64, Unit>,
    end: u64,
    /// Per actor, the units of things that name it or whose own it is.
    beside: BTreeMap<Tid, BTreeSet<Unit>>,
    loaded: bool,
}

impl Default for Set {
    fn default() -> Set {
        Set { naming: Stamped::new("opens: naming"), things: BTreeMap::new(), by_actor: BTreeMap::new(), by_side: BTreeMap::new(), wants: BTreeSet::new(), open: BTreeSet::new(), at: BTreeMap::new(), log: BTreeMap::new(), end: 0, beside: BTreeMap::new(), loaded: false }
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

    pub(super) fn naming(&self, s: &Unit) -> Option<&Naming> {
        self.naming.get(s)
    }

    pub(super) fn thing_at(&self, address: &[u8; 32]) -> Option<Tid> {
        self.things.get(address).copied()
    }

    /// Whether T is wanted here: named to every peer, by its thing unit.
    pub(super) fn wanted(&self, t: &Tid) -> bool {
        self.naming.get(&Unit::thing(*t)).is_some_and(|n| n.class == SourceClass::Wanted)
    }

    /// Whether this node reads T.
    pub(super) fn reads(&self, t: &Tid) -> bool {
        self.naming.get(&Unit::thing(*t)).is_some_and(|n| n.class == SourceClass::Reader)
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
        reindex(&mut self.by_side, s, &was, &now, |n| n.names.union(&n.wanted_as).copied().collect());
        reindex(&mut self.beside, s, &was, &now, |n| n.names.union(&n.behind).copied().collect());
        match now.is_some() && s.kind == UnitKind::Keys {
            true => drop(self.open.insert(s)),
            false => drop(self.open.remove(&s)),
        }
        if s.kind == UnitKind::Thing {
            match now.as_ref().is_some_and(|n| n.class == SourceClass::Wanted) {
                true => drop(self.wants.insert(s.tid)),
                false => drop(self.wants.remove(&s.tid)),
            }
        }
        let address = split(&s.name()).1;
        if now.is_some() {
            self.things.insert(address, s.tid);
        } else if [Unit::thing(s.tid), Unit::kept(s.tid), Unit::keys(s.tid)].iter().all(|u| self.naming.get(u).is_none()) {
            self.things.remove(&address);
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
    n.into_iter().flat_map(|n| n.names.union(&n.behind)).map(|t| Unit::keys(*t))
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

fn unit_of(kind: u8, t: Tid) -> Unit {
    match kind {
        0 => Unit::thing(t),
        1 => Unit::kept(t),
        _ => Unit::keys(t),
    }
}

/// This side's class for S where the two sides are `x`, where it names it (§4 Naming): of a thing of its side alone, the
/// role the grants give the peer's is what S needs, read for a thing unit, sync for a kept one. A wanted thing is named to
/// anyone; a key unit as `open_class` says.
fn named_to(n: Option<&Naming>, s: &Unit, x: &Sides) -> Option<SourceClass> {
    let n = n.filter(|n| s.kind != UnitKind::Keys && n.of_side(&x.own))?;
    let need = if s.kind == UnitKind::Thing { Role::Read } else { Role::Sync };
    match n.class {
        SourceClass::Wanted => Some(n.class),
        _ => (n.role(&x.peer) >= Some(need)).then_some(n.class),
    }
}

/// Whether a unit of S's kind is shared by two sides of these classes (§4 Fitting).
fn fits(s: &Unit, a: SourceClass, b: SourceClass) -> bool {
    use SourceClass::*;
    match s.kind {
        UnitKind::Thing => matches!((a, b), (Reader, Reader) | (Wanted, Reader) | (Reader, Wanted)),
        UnitKind::Kept => matches!((a, b), (Reader | Store, Reader | Store | Wanted) | (Wanted, Reader | Store)),
        UnitKind::Keys => matches!((a, b), (Open, Open)),
    }
}

/// A Units message.
pub(super) struct Page {
    pub kind: UnitsKind,
    pub n: u64,
    pub round: u64,
    pub units: Vec<Named>,
    pub more: bool,
    pub at: Option<RecordAt>,
}

/// A page sent and not answered.
#[derive(Clone, Debug)]
struct Sent {
    /// A list's round, and whether it was its last page.
    list: Option<(u64, bool)>,
    names: Vec<Named>,
    /// Read answered, the peer was told up to this position, with these sides.
    ack: Option<(u64, Arc<Sides>)>,
    /// Read answered, the peer has these things' Shows, sent before it: what gives this side its role, what ended it.
    shows: Vec<(Tid, [u8; 32])>,
    ends: Vec<Tid>,
}

/// One connection's statements.
#[derive(Clone, Debug, Default)]
pub(super) struct Sharing {
    pages: VecDeque<Sent>,
    answers: u64,
    /// The latest round, the units this side could name as it began, with the position then, and the peer's
    /// count.
    round: u64,
    own: Vec<Unit>,
    upto: u64,
    peer: Option<u64>,
    /// The units the peer's list gave so far, whatever they are.
    listed: u64,
    /// The round ended, or none was needed.
    own_found: bool,
    /// The units the peer's list named so far, and the things it said it wants.
    seen: BTreeSet<Unit>,
    wanted: BTreeSet<UnitName>,
    /// What is to be judged and stated: units, names owed whose unit may be gone, key units.
    units: BTreeSet<Unit>,
    names: BTreeSet<UnitName>,
    open: BTreeSet<Unit>,
    /// The two sides at the last statement; `again`: they may have moved.
    stated_as: Arc<Sides>,
    again: bool,
}

impl Sharing {
    /// Whether S is to be stated yet.
    pub(super) fn states(&self, s: &Unit) -> bool {
        self.units.contains(s)
    }

    pub(super) fn idle(&self) -> bool {
        self.pages.is_empty() && self.units.is_empty() && self.names.is_empty() && self.open.is_empty()
    }

    /// Whether the peer owes an answer, its size or its list. (Its list is owed while this side's round is
    /// open and it lists; both come after a size this side sent.)
    pub(super) fn owed(&self) -> bool {
        !self.pages.is_empty() || self.round > 0 && !self.own_found
    }

    /// The pages sent and not answered.
    pub(super) fn out(&self) -> usize {
        self.pages.len()
    }

    pub(super) fn answers(&self) -> u64 {
        self.answers
    }

    pub(super) fn again(&mut self) {
        self.again = true;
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
        match s.kind {
            UnitKind::Keys => self.open_class(rid, s).then_some(SourceClass::Open),
            _ => named_to(self.set.naming.get(s), s, self.sides_of(rid)?),
        }
    }

    /// Whether this side names key unit S to `rid`'s peer (spec/sync-opens.md §4 Naming): beside what it names the peer;
    /// of the two actors shown; and in answer, beside a thing it wants, or one naming the peer's actor whose role it cannot
    /// judge yet.
    ///
    /// Invariant: of an actor no thing of this side names, nobody is told.
    fn open_class(&self, rid: RecordId, s: &Unit) -> bool {
        if self.set.naming.get(s).is_none() {
            return false;
        }
        if self.reaches(rid, s) {
            return true;
        }
        let Some(c) = self.on.get(&rid).and_then(|c| self.conns.get(c)) else { return false };
        let peer = c.peer.map(|p| p.0);
        let theirs = peer == Some(s.tid);
        if c.own == Some(s.tid) || theirs && c.bind.dialer {
            return true;
        }
        let asked = || self.records.get(&rid).is_some_and(|r| r.asks.contains(&s.name()));
        let of_side = |n: &Naming| n.of_side(&c.sides.own) && n.names.contains(&s.tid) && (n.class == SourceClass::Wanted || peer.is_some_and(|p| n.names.contains(&p)));
        (theirs || asked()) && self.set.beside.get(&s.tid).into_iter().flatten().filter_map(|u| self.set.naming.get(u)).any(of_side)
    }

    /// Whether this side may name `rid`'s peer, as reader or store, a thing beside which key unit S goes: a thing's own
    /// actors beside its thing unit alone.
    pub(super) fn reaches(&self, rid: RecordId, s: &Unit) -> bool {
        let Some(x) = self.sides_of(rid) else { return false };
        self.set.beside.get(&s.tid).into_iter().flatten().any(|u| {
            let n = self.set.naming.get(u);
            named_to(n, u, x).is_some_and(|c| c != SourceClass::Wanted) && n.is_some_and(|n| n.names.contains(&s.tid) || u.kind == UnitKind::Thing)
        })
    }

    /// Whether S, shared with `rid`'s peer, counts there is read again (`Record::asides`): a key unit only where
    /// this side names the peer a thing beside it.
    fn weigh(&mut self, rid: RecordId, s: Unit, moved: &mut Vec<Moved>) {
        let aside = s.kind == UnitKind::Keys && self.records.get(&rid).is_some_and(|r| r.members.contains_key(&s)) && !self.reaches(rid, &s);
        let Some(r) = self.records.get_mut(&rid) else { return };
        if !(if aside { r.asides.insert(s) } else { r.asides.remove(&s) }) {
            return;
        }
        self.stamps.peers.wrote(&s, true);
        if let Some(src) = self.source(rid) {
            self.stamps.record_members.wrote(&(src, s), true);
            if self.records.get(&rid).is_some_and(|r| r.members.contains_key(&s)) {
                moved.push(Moved::Counts(self.on.get(&rid).copied(), src, s));
            }
        }
    }

    pub(super) fn weigh_all(&mut self, rid: RecordId, moved: &mut Vec<Moved>) {
        let of: Vec<Unit> = self.records.get(&rid).into_iter().flat_map(|r| r.members.keys()).filter(|s| s.kind == UnitKind::Keys).copied().collect();
        of.into_iter().for_each(|s| self.weigh(rid, s, moved));
    }

    /// Whether `conn`'s peer is served S, not only pulled from: where this node wants S's thing, only a peer the
    /// grants give a role as far as it is held here.
    ///
    /// Invariant: a wanted thing is named to every peer and taken from whoever says it holds it, so that the two
    /// share it says nothing of the peer.
    pub fn gives(&self, conn: ConnId, s: &Unit) -> bool {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return false };
        let role = || self.set.naming.get(&Unit::thing(s.tid)).zip(self.sides_of(rid)).is_some_and(|(n, x)| n.role(&x.peer).is_some());
        match s.kind {
            UnitKind::Keys => self.own(rid, s).is_some(),
            _ => self.shares(rid, &s.tid) && (!self.set.wanted(&s.tid) || role()),
        }
    }

    /// Whether what `rid` shares of S stands by the grants held here now.
    pub(super) fn serves(&self, rid: RecordId, s: &Unit) -> bool {
        self.records.get(&rid).is_some_and(|r| !r.asides.contains(s)) && self.sides_of(rid).is_some_and(|x| self.serves_as(rid, x, s))
    }

    /// `serves`, were the two sides `x`.
    pub(super) fn serves_as(&self, rid: RecordId, x: &Sides, s: &Unit) -> bool {
        match s.kind {
            UnitKind::Keys => self.set.naming.get(s).is_some() && self.records.get(&rid).is_some_and(|r| r.members.contains_key(s)),
            // (what is shared of a wanted thing may be its kept unit)
            _ => named_to(self.set.naming.get(s), s, x).is_some() || named_to(self.set.naming.get(&Unit::thing(s.tid)), &Unit::thing(s.tid), x) == Some(SourceClass::Wanted),
        }
    }

    pub(super) fn shares(&self, rid: RecordId, t: &Tid) -> bool {
        self.records.get(&rid).is_some_and(|r| r.members.contains_key(&Unit::thing(*t)) || r.members.contains_key(&Unit::kept(*t)))
    }

    // ---- what this side may name moved ----

    pub(super) fn set_due(&mut self, ctx: &mut Ctx, due: &Due, moved: &mut Vec<Moved>) {
        let units: Vec<(Unit, Option<Naming>)> = due.units.iter().map(|s| (*s, ctx.holds.naming(s))).collect();
        let noted = units.iter().filter(|(s, _)| s.kind != UnitKind::Keys);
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
        for c in self.conns.values_mut() {
            c.share.open.extend(open.iter().chain(Some(&s).filter(|s| s.kind == UnitKind::Keys)));
            if s.kind != UnitKind::Keys && named_to(was.as_ref(), &s, &c.share.stated_as) != named_to(now.as_ref(), &s, &c.sides) {
                c.share.units.insert(s);
            }
        }
        for u in &open {
            for rid in self.stamps.held.get(u).cloned().unwrap_or_default() {
                self.weigh(rid, *u, moved);
            }
        }
        if s.kind == UnitKind::Keys && now.is_some() {
            return;
        }
        // what rests on a naming that went or changed its class: a wanted thing's on either of its units
        let wanted = s.kind != UnitKind::Keys && was.as_ref().is_some_and(|n| n.class == SourceClass::Wanted) && now.as_ref().is_none_or(|n| n.class != SourceClass::Wanted);
        let on: Vec<Unit> = if wanted { vec![Unit::thing(s.tid), Unit::kept(s.tid)] } else { vec![s] };
        for u in on {
            for rid in self.stamps.held.get(&u).cloned().unwrap_or_default() {
                let Some(m) = self.records.get(&rid).and_then(|r| r.members.get(&u)).copied() else { continue };
                if wanted && m.own != SourceClass::Wanted {
                    continue;
                }
                let own = now.as_ref().filter(|_| u == s).map(|n| n.class).filter(|c| fits(&u, *c, m.class));
                if own.is_none() {
                    self.owe(rid, s.name());
                }
                self.set_member(rid, u, own.map(|own| Member { own, ..m }), moved);
            }
        }
        if s.kind == UnitKind::Thing {
            self.founds_due.insert(s.tid);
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
            c.share.names.insert(name);
        }
    }

    // ---- finding and stating ----

    /// `conn` took its record: states what moved since it was last told, or finds what the two share.
    pub(super) fn begin(&mut self, ctx: &mut Ctx, conn: ConnId) {
        self.pass_on(conn);
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(r) = self.record_on(conn) else { return };
        let unheard: Vec<Tid> = r.shown.iter().filter(|x| *x.1 == super::show::UNHEARD).map(|x| *x.0).collect();
        if let Some(c) = self.conns.get_mut(&conn) {
            unheard.into_iter().for_each(|t| c.show.refused(t));
        }
        let Some(r) = self.record_on(conn) else { return };
        if !r.found {
            // what this side names no more is in no list: the end of a want above all
            let gone = |n: &&UnitName| self.set.thing_at(&split(n).1).is_none_or(|t| self.own(rid, &unit_of(split(n).0, t)).is_none());
            let gone: Vec<UnitName> = r.owing.iter().filter(gone).copied().collect();
            for n in self.ends_between(ctx, conn) {
                self.owe(rid, n);
            }
            if let Some(c) = self.conns.get_mut(&conn) {
                c.share.names.extend(gone);
            }
            return self.begin_round(ctx, conn, 1);
        }
        let units: Vec<Unit> = self.set.log.range(r.told + 1..).map(|x| *x.1).collect();
        let (names, told_as) = (r.owing.clone(), r.told_as.clone());
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.share = Sharing { units: units.into_iter().collect(), names, stated_as: told_as, again: true, own_found: true, ..Sharing::default() };
        self.all_open(conn);
    }

    /// The units of this side that are in no list as a role there of either side ended: with no record, neither end can tell
    /// whether the other heard of it (spec/sync-opens.md §4 Finding).
    fn ends_between(&self, ctx: &mut Ctx, conn: ConnId) -> Vec<UnitName> {
        let Some(x) = self.conns.get(&conn).map(|c| c.sides.clone()) else { return Vec::new() };
        let of = x.peer.keys().map(By::actor).filter(|a| !a.is_public()).filter_map(|a| self.set.by_side.get(a));
        let all: BTreeSet<&Unit> = of.flatten().filter(|s| self.set.naming.get(s).is_some_and(|n| n.of_side(&x.own) && n.class != SourceClass::Wanted)).collect();
        all.into_iter().filter(|s| named_to(self.set.naming.get(s), s, &x).is_none() || self.pass.ended(&s.tid)).filter(|s| self.pass.ended(&s.tid) || !ctx.holds.ended(&s.tid, &x.peer).is_empty()).map(|s| s.name()).collect()
    }

    /// Every key unit that may go on `conn` is judged.
    fn all_open(&mut self, conn: ConnId) {
        let Some(r) = self.record_on(conn) else { return };
        // what the lists left out reaches some too (§4 Finding)
        let open: BTreeSet<Unit> = r.open.keys().chain(&self.set.open).copied().collect();
        if let Some(c) = self.conns.get_mut(&conn) {
            c.share.open.extend(open);
        }
    }

    /// The units this side may name where the sides are `x`, as reader or store.
    fn listable(&self, x: &Sides) -> Vec<Unit> {
        let all: BTreeSet<Unit> = x.peer.keys().filter_map(|a| self.set.by_actor.get(a)).flatten().copied().collect();
        all.into_iter().filter(|s| named_to(self.set.naming.get(s), s, x).is_some_and(|c| c != SourceClass::Wanted)).collect()
    }

    /// Begins round `round`: this side's size goes.
    fn begin_round(&mut self, ctx: &mut Ctx, conn: ConnId, round: u64) {
        let Some(c) = self.conns.get(&conn) else { return };
        let own = self.listable(&c.sides);
        let shown = [c.own, c.peer.map(|p| p.0)];
        let upto = self.set.end;
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let n = own.len() as u64;
        (c.share.round, c.share.own, c.share.upto, c.share.peer, c.share.own_found) = (round, own, upto, None, false);
        c.share.seen.clear();
        c.share.listed = 0;
        c.share.stated_as = c.sides.clone();
        let rec = c.rec;
        if let Some(rid) = rec
            && let Some(r) = self.records.get_mut(&rid)
            && std::mem::replace(&mut r.found, false)
        {
            self.dirty(rid).core = true;
        }
        // wanted things and the actors shown are in no list; stated first, the peer takes none for refused
        let mut wants = Vec::new();
        if let Some(rid) = rec {
            let things = self.set.wants.iter().map(|t| Unit::thing(*t));
            let keys = shown.into_iter().flatten().map(Unit::keys);
            wants = things.chain(keys).filter_map(|s| Some((s, self.own(rid, &s)?))).map(|(s, c)| Named::new(s.name(), Some(c))).collect();
            for s in shown.into_iter().flatten().map(Unit::keys).filter(|s| self.own(rid, s).is_some()).collect::<Vec<_>>() {
                if self.records.get_mut(&rid).is_some_and(|r| r.open.insert(s, SourceClass::Open).is_none()) {
                    self.dirty(rid).open.insert(s);
                }
            }
        }
        self.send_pages(ctx, conn, wants, None);
        ctx.wire.push(conn, Msg::Units { kind: UnitsKind::Size, n, round, units: Vec::new(), more: false, at: None });
    }

    /// The peer's size of a round: of two sides naming as many, the one of the lower challenge lists.
    fn sized(&mut self, ctx: &mut Ctx, conn: ConnId, n: u64, round: u64) {
        let Some(at) = self.conns.get(&conn).map(|c| c.share.round) else { return };
        if round > at {
            self.begin_round(ctx, conn, round);
        }
        let Some(c) = self.conns.get_mut(&conn).filter(|c| c.share.round == round && c.share.peer.is_none()) else { return };
        (c.share.peer, c.share.answers) = (Some(n), c.share.answers + 1);
        let ours = c.share.own.len() as u64;
        if ours > n || ours == n && c.bind.higher() {
            return;
        }
        let own = c.share.own.clone();
        let names = own.iter().filter_map(|s| Some(Named::new(s.name(), Some(named_to(self.set.naming.get(s), s, &self.conns.get(&conn)?.sides)?)))).collect();
        self.send_pages(ctx, conn, names, Some(round));
    }

    /// Sends `names` as a round's list (one page at least) or as names.
    fn send_pages(&mut self, ctx: &mut Ctx, conn: ConnId, names: Vec<Named>, list: Option<u64>) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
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
        if list.is_none() {
            pages.retain(|p| !p.is_empty());
        }
        let last = pages.len().saturating_sub(1);
        for (i, names) in pages.into_iter().enumerate() {
            for n in &names {
                if let Some(r) = self.records.get_mut(&rid)
                    && r.owing.insert(n.unit)
                {
                    self.dirty(rid).owing.insert(n.unit);
                }
            }
            let (kind, round, more) = match list {
                Some(r) => (UnitsKind::List, r, i < last),
                None => (UnitsKind::Name, 0, false),
            };
            let at = self.record_write(ctx, rid);
            ctx.wire.push(conn, Msg::Units { kind, n: 0, round, units: names.clone(), more, at });
            if let Some(c) = self.conns.get_mut(&conn) {
                c.share.pages.push_back(Sent { list: list.map(|r| (r, i == last)), names, ack: None, shows: Vec::new(), ends: Vec::new() });
            }
        }
    }

    /// A page naming nothing, whose answer says the peer has `shows` and `ends`.
    pub(super) fn send_receipt(&mut self, ctx: &mut Ctx, conn: ConnId, shows: Vec<(Tid, [u8; 32])>, ends: Vec<Tid>) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let at = self.record_write(ctx, rid);
        ctx.wire.push(conn, Msg::Units { kind: UnitsKind::Name, n: 0, round: 0, units: Vec::new(), more: false, at });
        if let Some(c) = self.conns.get_mut(&conn) {
            c.share.pages.push_back(Sent { list: None, names: Vec::new(), ack: None, shows, ends });
        }
    }

    /// States every change of this side's naming on `conn` (§4 Statements), once the two found what they share.
    pub(super) fn state_due(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        if !self.agreed(conn) || !self.record_on(conn).is_some_and(|r| r.found) {
            return;
        }
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(c) = self.conns.get_mut(&conn) else { return };
        if c.share.idle() && !c.share.again {
            return;
        }
        let (mut units, mut open) = (std::mem::take(&mut c.share.units), BTreeSet::new());
        if std::mem::take(&mut c.share.again) {
            let (was, now) = (&c.share.stated_as, &c.sides);
            let turned = |a: &osis_engine::sync::Roles, b: &osis_engine::sync::Roles| a.iter().filter(|(k, r)| b.get(k) != Some(r)).chain(b.iter().filter(|(k, r)| a.get(k) != Some(r))).map(|x| *x.0).collect::<BTreeSet<By>>();
            let peer = turned(&was.peer, &now.peer).into_iter().filter_map(|a| self.set.by_actor.get(&a));
            let own = turned(&was.own, &now.own).into_iter().filter_map(|a| self.set.by_side.get(a.actor()));
            for s in peer.chain(own).flatten() {
                let n = self.set.naming.get(s);
                if named_to(n, s, was) != named_to(n, s, now) {
                    units.insert(*s);
                    open.extend(self.set.open_from(s));
                }
            }
            open.extend([c.own, c.peer.map(|p| p.0)].into_iter().flatten().map(Unit::keys));
        }
        let stated = c.sides.clone();
        c.share.stated_as = stated.clone();
        let mut owed = std::mem::take(&mut c.share.names);
        // a name owed whose unit this side still names is judged with the rest
        let mut lost = BTreeSet::new();
        owed.retain(|name| {
            let (kind, address) = split(name);
            let Some(t) = self.set.thing_at(&address) else { return true };
            let s = unit_of(kind, t);
            if self.set.naming.get(&s).is_none() {
                // the unit is held no more, its thing is: what ended the peer's role there is told as for any other
                if let Some(c) = self.conns.get_mut(&conn).filter(|_| kind < 2) {
                    c.show.ended(t);
                }
                return true;
            }
            if kind < 2 {
                units.insert(s);
            } else {
                open.insert(s);
                lost.insert(s);
            }
            false
        });
        let (mut gone, mut named): (Vec<Named>, Vec<Named>) = (owed.into_iter().map(|n| Named::new(n, None)).collect(), Vec::new());
        for s in units {
            if let Some(own) = self.own(rid, &s) {
                // Invariant: a unit is shared anew at both ends or at neither, as each end's place in the other's log
                // stands for as long as it is. One not shared here whose last statement was not answered may be
                // shared there still: it ends there first
                if self.records.get(&rid).is_some_and(|r| r.owing.contains(&s.name()) && !r.members.contains_key(&s)) {
                    gone.push(Named::new(s.name(), None));
                }
                named.push(Named::new(s.name(), Some(own)));
                continue;
            }
            let shared = self.unshare(rid, s, moved);
            if shared || self.records.get(&rid).is_some_and(|r| r.owing.contains(&s.name())) {
                gone.push(Named::new(s.name(), None));
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.show.ended(s.tid);
                }
            }
        }
        open.extend(self.conns.get_mut(&conn).map(|c| std::mem::take(&mut c.share.open)).unwrap_or_default());
        for s in open {
            let own = self.own(rid, &s);
            let Some(r) = self.records.get_mut(&rid) else { return };
            let (owing, member) = (r.owing.contains(&s.name()), r.members.get(&s).copied());
            let was = match own {
                Some(c) => r.open.insert(s, c),
                None => r.open.remove(&s),
            };
            if was != own {
                self.dirty(rid).open.insert(s);
            }
            if own.is_none() && (owing || was.is_some()) {
                gone.push(Named::new(s.name(), None));
            // Invariant: one this side names only as the peer does, its answer says; stated besides while a statement is
            // out, two sides that stop naming it at once would go on naming it to each other and taking it back
            } else if own.is_some() && (was != own || owing && (lost.contains(&s) || self.reaches(rid, &s))) {
                // as for any other: one the peer may share still ends there first
                if owing && member.is_none() {
                    gone.push(Named::new(s.name(), None));
                }
                named.push(Named::new(s.name(), own));
            }
            if let Some(m) = member {
                self.set_member(rid, s, own.filter(|c| fits(&s, *c, m.class)).map(|own| Member { own, ..m }), moved);
            }
        }
        // the write that ended a role goes before the statement that its thing is named no more
        self.show_ended(ctx, conn);
        gone.extend(named);
        self.send_pages(ctx, conn, gone, None);
        let ack = (self.set.end, stated);
        match self.conns.get_mut(&conn).and_then(|c| c.share.pages.back_mut()) {
            Some(p) => p.ack = Some(ack),
            None => self.told(rid, ack),
        }
    }

    /// The dialer of a connection that runs without a record, as the listener lacked its actor's keys, asks for one once the
    /// two share a thing by a role of each: the listener has them now. Once by the same keys, whatever it answers.
    pub(super) fn asks_record(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get(&conn).filter(|c| c.bind.dialer && !c.link && c.runs() && c.asked != c.signed && c.of().is_some()) else { return };
        let Some(r) = c.rec.and_then(|r| self.records.get(&r)).filter(|r| !r.kept()) else { return };
        let by_role = |s: &Unit| self.set.naming.get(s).is_some_and(|n| [&c.sides.own, &c.sides.peer].iter().all(|x| x.keys().any(|a| !a.actor().is_public() && n.to.contains_key(a))));
        if !r.members.keys().any(by_role) {
            return;
        }
        if let Some(c) = self.conns.get_mut(&conn) {
            c.asked = c.signed.clone();
        }
        self.offer_records(ctx, conn);
    }

    fn told(&mut self, rid: RecordId, (at, sides): (u64, Arc<Sides>)) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        if (r.told, &r.told_as) != (at, &sides) {
            (r.told, r.told_as) = (at, sides);
            self.dirty(rid).core = true;
        }
    }

    // ---- what the peer states ----

    pub(super) fn units(&mut self, ctx: &mut Ctx, conn: ConnId, p: Page, moved: &mut Vec<Moved>) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        if let Some(at) = p.at {
            self.peer_gave(rid, at);
        }
        match p.kind {
            UnitsKind::Size => self.sized(ctx, conn, p.n, p.round),
            UnitsKind::Answer => self.page_answered(conn, p.units, moved),
            UnitsKind::List | UnitsKind::Name => {
                let list = p.kind == UnitsKind::List;
                let counts = !list || self.conns.get(&conn).is_some_and(|c| c.share.round == p.round && !c.share.own_found);
                let mut answer = Vec::new();
                if counts {
                    for n in &p.units {
                        self.peer_names(conn, rid, n, &mut answer, moved);
                    }
                }
                let at = self.record_write(ctx, rid);
                ctx.wire.push(conn, Msg::Units { kind: UnitsKind::Answer, n: 0, round: 0, units: answer, more: false, at });
                // Invariant: only what the peer owes is progress: names it states unasked, or a list longer than the
                // size it gave, keep nobody waiting on it (spec/sync-streams.md §1 Stall)
                if let Some(c) = self.conns.get_mut(&conn).filter(|_| list && counts) {
                    c.share.listed += p.units.len() as u64;
                    if !p.units.is_empty() && c.share.peer.is_some_and(|n| c.share.listed <= n) {
                        c.share.answers += 1;
                    }
                }
                if list && counts && !p.more {
                    self.round_found(conn, true, moved);
                }
            }
        }
    }

    /// One unit the peer names, or names no more: what it shares is computed again, and what this side names of
    /// it goes in `answer`.
    fn peer_names(&mut self, conn: ConnId, rid: RecordId, n: &Named, answer: &mut Vec<Named>, moved: &mut Vec<Moved>) {
        let (kind, address) = split(&n.unit);
        if n.class == Some(SourceClass::Wanted) && let Some(c) = self.conns.get_mut(&conn) {
            c.share.wanted.insert(n.unit);
        }
        self.asks(rid, n.unit, n.class);
        // a thing not held, nor wanted: as it is answered wherever nothing is known of it
        let Some(t) = self.set.thing_at(&address) else { return };
        let s = unit_of(kind, t);
        // what it shared as wanted ends with any other statement of the thing
        if kind == 0 && n.class != Some(SourceClass::Wanted) {
            for u in [Unit::thing(t), Unit::kept(t)] {
                if self.records.get(&rid).and_then(|r| r.members.get(&u)).is_some_and(|m| m.class == SourceClass::Wanted) {
                    self.set_member(rid, u, None, moved);
                }
            }
        }
        let Some(class) = n.class else {
            // it may have come to hold T, and lack what gives this node its role there
            if kind < 2 && let Some(c) = self.conns.get_mut(&conn) {
                c.show.refused(t);
            }
            return self.set_member(rid, s, None, moved);
        };
        if kind == 2 {
            let own = self.own(rid, &s);
            if let (Some(c), Some(r)) = (own, self.records.get_mut(&rid))
                && r.open.insert(s, c) != own
            {
                self.dirty(rid).open.insert(s);
            }
        }
        match self.fitting(rid, s, class) {
            Some((u, own)) => {
                self.set_member(rid, u, Some(Member { class, own }), moved);
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.share.seen.insert(u);
                }
                answer.push(match own {
                    SourceClass::Wanted if kind < 2 => Named::new(Unit::thing(t).name(), Some(own)),
                    _ => Named::new(u.name(), Some(own)),
                });
            }
            None => {
                self.set_member(rid, s, None, moved);
                let role = self.sides_of(rid).and_then(|x| self.set.naming.get(&Unit::thing(t))?.role(&x.peer));
                if kind < 2 && role < Some(osis_base::Role::Read)
                    && let Some(c) = self.conns.get_mut(&conn)
                {
                    c.show.ended(t);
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
        let Some(t) = self.set.thing_at(&address) else { return };
        if open {
            // what this side names of it may turn on it
            if let Some(c) = self.on.get(&rid).and_then(|c| self.conns.get_mut(c)) {
                c.share.open.insert(Unit::keys(t));
            }
            return;
        }
        self.founds_due.insert(t);
        [Unit::thing(t), Unit::kept(t)].iter().for_each(|s| self.stamps.peers.wrote(s, true));
    }

    /// What `rid`'s peer asks for is looked at again: its record is in memory again, or its role may have moved.
    pub(super) fn asked_again(&mut self, rid: RecordId) {
        let asks = self.records.get(&rid).into_iter().flat_map(|r| &r.asks);
        self.founds_due.extend(asks.filter_map(|n| self.set.thing_at(&split(n).1)).collect::<Vec<_>>());
    }

    /// The unit this side shares with a peer naming `s` as `class`, and its own class there.
    fn fitting(&self, rid: RecordId, s: Unit, class: SourceClass) -> Option<(Unit, SourceClass)> {
        if s.kind != UnitKind::Keys && self.set.wanted(&s.tid) {
            self.own(rid, &Unit::thing(s.tid))?;
            return fits(&s, SourceClass::Wanted, class).then_some((s, SourceClass::Wanted));
        }
        let units = if class == SourceClass::Wanted && s.kind != UnitKind::Keys { vec![s, Unit::kept(s.tid)] } else { vec![s] };
        units.into_iter().find_map(|u| self.own(rid, &u).filter(|own| fits(&u, *own, class)).map(|own| (u, own)))
    }

    /// The answer to the oldest page out.
    fn page_answered(&mut self, conn: ConnId, answer: Vec<Named>, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let (Some(mut page), Some(rid)) = (c.share.pages.pop_front(), c.rec) else { return };
        c.share.answers += u64::from(page.shows.is_empty() && page.ends.is_empty());
        let round = c.share.round;
        let later: BTreeSet<UnitName> = c.share.pages.iter().flat_map(|p| p.names.iter().map(|n| n.unit)).collect();
        let mut said: BTreeMap<[u8; 32], Vec<Named>> = BTreeMap::new();
        for n in answer {
            said.entry(split(&n.unit).1).or_default().push(n);
        }
        for n in page.names.iter().filter(|_| page.list.is_none_or(|(r, _)| r == round)) {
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
            let Some(t) = self.set.thing_at(&address) else { continue };
            if kind < 2 && n.class == Some(SourceClass::Wanted) {
                // the want ended while the answer was on its way: the peer still counts on it
                if !self.set.wanted(&t) && !later.contains(&n.unit) {
                    self.owe(rid, n.unit);
                }
                for u in [Unit::thing(t), Unit::kept(t)] {
                    let class = theirs.iter().find(|x| x.unit == u.name()).and_then(|x| x.class);
                    let fit = class.filter(|c| self.set.wanted(&t) && fits(&u, SourceClass::Wanted, *c));
                    self.set_member(rid, u, fit.map(|class| Member { class, own: SourceClass::Wanted }), moved);
                }
                continue;
            }
            let s = unit_of(kind, t);
            self.stamps.peers.wrote(&s, true);
            // Invariant: what this side named no more was shared no more as it said so. If it is shared again, the peer
            // named it since, which the answer to the earlier word does not speak of
            if n.class.is_none() {
                continue;
            }
            let class = theirs.iter().find(|x| x.unit == n.unit || kind < 2 && x.class == Some(SourceClass::Wanted)).and_then(|x| x.class);
            let own = self.own(rid, &s);
            let now = own.zip(class).filter(|(o, c)| fits(&s, *o, *c)).map(|(own, class)| Member { class, own });
            if kind < 2 && own.is_some() && now.is_none() && class.is_none()
                && let Some(c) = self.conns.get_mut(&conn)
            {
                c.show.refused(t);
            }
            if kind == 2 || !self.set.wanted(&t) {
                self.set_member(rid, s, now, moved);
            }
        }
        if let Some(ack) = page.ack {
            self.told(rid, ack);
        }
        self.heard_shows(rid, std::mem::take(&mut page.shows));
        self.heard_ends(rid, std::mem::take(&mut page.ends));
        if page.list == Some((round, true)) {
            self.round_found(conn, false, moved);
        }
    }

    /// Both lists of the round are known (`listed`: the peer listed): from here each change alone is stated.
    fn round_found(&mut self, conn: ConnId, listed: bool, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn).filter(|c| !c.share.own_found) else { return };
        let Some(rid) = c.rec else { return };
        c.share.own_found = true;
        c.share.answers += 1;
        let (upto, as_of, seen) = (c.share.upto, c.share.stated_as.clone(), std::mem::take(&mut c.share.seen));
        c.share.again = true;
        let wanted = std::mem::take(&mut c.share.wanted);
        let own = std::mem::take(&mut c.share.own);
        if listed {
            for s in own.iter().filter(|s| !seen.contains(s)) {
                // one kept in a blind store its reader may hold only once named to it
                match self.set.naming.get(s).is_some_and(|n| n.class == SourceClass::Store) {
                    true => drop(c.share.units.insert(*s)),
                    false => c.show.refused(s.tid),
                }
            }
        }
        c.share.units.extend(self.set.log.range(upto + 1..).map(|x| *x.1));
        // it said all it wants ahead of its size: a want it had before and did not say is over
        let over: Vec<UnitName> = self.records.get(&rid).into_iter().flat_map(|r| &r.asks).filter(|n| split(n).0 == 0 && !wanted.contains(n)).copied().collect();
        over.into_iter().for_each(|n| self.asks(rid, n, None));
        if let Some(r) = self.records.get_mut(&rid) {
            r.found = true;
            self.dirty(rid).core = true;
            let stale: Vec<Unit> = match listed {
                true => self.records.get(&rid).into_iter().flat_map(|r| r.members.iter()).filter(|(s, m)| s.kind != UnitKind::Keys && m.own != SourceClass::Wanted && m.class != SourceClass::Wanted && !seen.contains(s)).map(|x| *x.0).collect(),
                false => Vec::new(),
            };
            for s in stale {
                self.set_member(rid, s, None, moved);
            }
        }
        self.told(rid, (upto, as_of));
        self.stamps.peers.wrote("conns", true);
        self.all_open(conn);
    }

    // ---- the shared set ----

    /// S is shared with `rid`'s peer no more; whether it was.
    fn unshare(&mut self, rid: RecordId, s: Unit, moved: &mut Vec<Moved>) -> bool {
        let was = self.records.get(&rid).is_some_and(|r| r.members.contains_key(&s));
        self.set_member(rid, s, None, moved);
        was
    }

    /// S is shared as `now` with record `rid`'s peer.
    pub(super) fn set_member(&mut self, rid: RecordId, s: Unit, now: Option<Member>, moved: &mut Vec<Moved>) {
        let conn = self.on.get(&rid).copied();
        let Some(src) = self.source(rid) else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        let was = match now {
            Some(m) => r.members.insert(s, m),
            None => r.members.remove(&s),
        };
        if was == now {
            return;
        }
        #[cfg(debug_assertions)]
        osis_base::trace::note(|| format!("opens: {s:?} on {conn:?}: {was:?} -> {now:?}"));
        self.dirty(rid).members.insert(s);
        self.weigh(rid, s, moved);
        self.stamps.record_members.wrote(&(src, s), now.is_some());
        self.stamps.peers.wrote(&s, true);
        if was.is_none() != now.is_none() {
            self.share_index(s, rid, now.is_some());
        } else {
            // its holding rests on this side's class there (`leave`), whether a connection holds the record or none
            self.stamps.sources.wrote_added(&(s, src), true, true);
        }
        if s.is_kept() {
            self.founds_due.insert(s.tid);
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
        let (s, u) = (Unit::kept(*t), Unit::thing(*t));
        let (kept, thing) = (s.name(), u.name());
        self.set.reads(t) && self.askers.get(&split(&kept).1).into_iter().flatten().any(|rid| {
            let Some((r, role)) = self.records.get(rid).zip(self.sides_of(*rid).and_then(|x| self.set.naming.get(&u).filter(|n| n.of_side(&x.own))?.role(&x.peer))) else { return false };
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
        self.founds_due.extend(self.stamps.held.keys().filter(|s| s.is_kept()).map(|s| s.tid));
    }
}
