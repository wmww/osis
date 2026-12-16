//! What two nodes share (spec/sync-opens.md §4): what this side names, the statements of it, finding what is
//! shared with a peer of no record, and the shared set computed from the two sides' statements.
//!
//! A log goes beside: it is named for things already shared, so it is judged again as those come and go, and
//! is no part of finding.

use super::{Ctx, Due, Member, Moved, LeftAt, Naming, Opens};
use crate::types::{ConnId, RecordId, SourceClass, Unit, UnitName};
use osis_base::memo::Stamped;
use osis_base::{Actor, Role, Tid};
use osis_blob::UnitKind;
use osis_proto::limits::{MAX_UNITS, REPLY_BUDGET};
use osis_proto::{Msg, Named, RecordAt, UnitsKind};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What this side may name, and the held-set log of it.
#[derive(Clone, Debug)]
pub(super) struct Set {
    naming: Stamped<Unit, Naming>,
    /// The things of `naming`, by address.
    things: BTreeMap<[u8; 32], Tid>,
    by_actor: BTreeMap<Actor, BTreeSet<Unit>>,
    /// The things wanted.
    wants: BTreeSet<Tid>,
    /// The held-set log: each unit's position, and the units by it. Logs have none.
    at: BTreeMap<Unit, u64>,
    log: BTreeMap<u64, Unit>,
    end: u64,
    /// Per thing, the logs this side may name for it.
    log_on: BTreeMap<Tid, BTreeSet<Unit>>,
    loaded: bool,
}

impl Default for Set {
    fn default() -> Set {
        Set { naming: Stamped::new("opens: naming"), things: BTreeMap::new(), by_actor: BTreeMap::new(), wants: BTreeSet::new(), at: BTreeMap::new(), log: BTreeMap::new(), end: 0, log_on: BTreeMap::new(), loaded: false }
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
        let actors = |n: &Option<Naming>| n.iter().flat_map(|n| n.to.keys().copied()).collect::<BTreeSet<Actor>>();
        let fors = |n: &Option<Naming>| n.iter().flat_map(|n| n.fors.iter().copied()).collect::<BTreeSet<Tid>>();
        let ((a, b), (f, g)) = ((actors(&was), actors(&now)), (fors(&was), fors(&now)));
        for x in a.difference(&b) {
            drop_from(&mut self.by_actor, x, &s);
        }
        for x in b.difference(&a) {
            self.by_actor.entry(*x).or_default().insert(s);
        }
        for x in f.difference(&g) {
            drop_from(&mut self.log_on, x, &s);
        }
        for x in g.difference(&f) {
            self.log_on.entry(*x).or_default().insert(s);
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
        } else if [Unit::thing(s.tid), Unit::kept(s.tid), Unit::log(s.tid)].iter().all(|u| self.naming.get(u).is_none()) {
            self.things.remove(&address);
        }
        was
    }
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
        _ => Unit::log(t),
    }
}

/// This side's class for S toward a peer served as `actors`, where it names it: the role the roster gives
/// them is what S needs, read for a thing unit, sync for a kept one. A wanted thing is named to anyone; a log
/// for what is shared alone (`log_fors`).
fn named_to(n: Option<&Naming>, s: &Unit, actors: &BTreeMap<Actor, Role>) -> Option<SourceClass> {
    let n = n?;
    let need = if s.kind == UnitKind::Thing { Role::Read } else { Role::Sync };
    match n.class {
        SourceClass::Wanted => Some(n.class),
        SourceClass::Follower => None,
        _ => (role_of(n, actors) >= Some(need)).then_some(n.class),
    }
}

/// The role a peer served as `actors` has by `n`'s roster.
fn role_of(n: &Naming, actors: &BTreeMap<Actor, Role>) -> Option<Role> {
    actors.iter().filter_map(|(a, most)| n.to.get(a).map(|r| *r.min(most))).max()
}

/// Whether a unit of S's kind is shared by two sides of these classes (§4 Fitting).
fn fits(s: &Unit, a: SourceClass, b: SourceClass) -> bool {
    use SourceClass::*;
    match s.kind {
        UnitKind::Thing => matches!((a, b), (Reader, Reader) | (Wanted, Reader) | (Reader, Wanted)),
        UnitKind::Kept => matches!((a, b), (Reader | Store, Reader | Store | Wanted) | (Wanted, Reader | Store)),
        UnitKind::Log => a == Follower && b == Follower,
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
    /// Read answered, the peer was told up to this position, as these actors.
    ack: Option<(u64, BTreeMap<Actor, Role>)>,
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
    /// The units the peer's list named so far.
    seen: BTreeSet<Unit>,
    /// What is to be judged and stated: units, names owed whose unit may be gone, logs.
    units: BTreeSet<Unit>,
    names: BTreeSet<UnitName>,
    logs: BTreeSet<Unit>,
    /// The actors the peer was served as at the last statement; `again`: they may have moved.
    stated_as: BTreeMap<Actor, Role>,
    again: bool,
}

impl Sharing {
    /// Whether S is to be stated yet.
    pub(super) fn states(&self, s: &Unit) -> bool {
        self.units.contains(s)
    }

    pub(super) fn idle(&self) -> bool {
        self.pages.is_empty() && self.units.is_empty() && self.names.is_empty() && self.logs.is_empty()
    }

    /// Whether the peer owes an answer, its size or its list. (Its list is owed while this side's round is
    /// open and it lists; both come after a size this side sent.)
    pub(super) fn owed(&self) -> bool {
        !self.pages.is_empty() || self.round > 0 && !self.own_found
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

    pub(super) fn actors_of(&self, rid: RecordId) -> Option<&BTreeMap<Actor, Role>> {
        match self.on.get(&rid).and_then(|c| self.conns.get(c)) {
            Some(c) => Some(&c.actors),
            None => self.records.get(&rid).map(|r| &r.actors),
        }
    }

    /// This side's class for S toward record `rid`'s peer.
    pub(super) fn own(&self, rid: RecordId, s: &Unit) -> Option<SourceClass> {
        named_to(self.set.naming.get(s), s, self.actors_of(rid)?)
    }

    /// Whether `conn`'s peer is served S, not only pulled from: where this node wants S's thing, only a peer the
    /// roster gives a role as far as it is held here; a log, where it is so of a thing it is shared for.
    ///
    /// Invariant: a wanted thing is named to every peer and taken from whoever says it holds it, so that the two
    /// share it says nothing of the peer.
    pub fn gives(&self, conn: ConnId, s: &Unit) -> bool {
        let Some((c, rid)) = self.conns.get(&conn).and_then(|c| Some((c, c.rec?))) else { return false };
        let gives = |t: &Tid| !self.set.wanted(t) || self.set.naming.get(&Unit::thing(*t)).is_some_and(|n| role_of(n, &c.actors).is_some());
        match s.kind {
            UnitKind::Log => self.log_fors(rid, s).iter().any(gives),
            _ => gives(&s.tid),
        }
    }

    /// Whether what `rid` shares of S stands by the roster held here now.
    pub(super) fn serves(&self, rid: RecordId, s: &Unit) -> bool {
        self.actors_of(rid).is_some_and(|a| self.serves_as(rid, a, s))
    }

    /// `serves`, were the peer served as `actors`.
    pub(super) fn serves_as(&self, rid: RecordId, actors: &BTreeMap<Actor, Role>, s: &Unit) -> bool {
        match s.kind {
            UnitKind::Log => self.set.naming.get(s).is_some() && self.records.get(&rid).is_some_and(|r| r.members.contains_key(s)),
            _ => self.set.wanted(&s.tid) || named_to(self.set.naming.get(s), s, actors).is_some(),
        }
    }

    pub(super) fn shares(&self, rid: RecordId, t: &Tid) -> bool {
        self.records.get(&rid).is_some_and(|r| r.members.contains_key(&Unit::thing(*t)) || r.members.contains_key(&Unit::kept(*t)))
    }

    /// The things this side names log S for to `rid`'s peer.
    fn log_fors(&self, rid: RecordId, s: &Unit) -> BTreeSet<Tid> {
        self.set.naming.get(s).map(|n| n.fors.iter().filter(|t| self.shares(rid, t)).copied().collect()).unwrap_or_default()
    }

    // ---- what this side may name moved ----

    pub(super) fn set_due(&mut self, ctx: &mut Ctx, due: &Due, moved: &mut Vec<Moved>) {
        let units: Vec<(Unit, Option<Naming>)> = due.units.iter().map(|s| (*s, ctx.holds.naming(s))).collect();
        let noted = units.iter().filter(|(s, _)| s.kind != UnitKind::Log);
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
            self.renamed(ctx, s, now, moved);
        }
    }

    /// S is named as `now` from here on.
    fn renamed(&mut self, ctx: &mut Ctx, s: Unit, now: Option<Naming>, moved: &mut Vec<Moved>) {
        let was = self.set.put(s, now.clone());
        if was == now {
            return;
        }
        if s.kind == UnitKind::Log {
            for c in self.conns.values_mut() {
                c.share.logs.insert(s);
            }
            if was.is_none() {
                self.hear_logs(ctx, &s);
            }
        } else {
            for c in self.conns.values_mut() {
                if named_to(was.as_ref(), &s, &c.share.stated_as) != named_to(now.as_ref(), &s, &c.actors) {
                    c.share.units.insert(s);
                }
            }
        }
        // what rests on a naming that went or changed its class: a wanted thing's on either of its units
        let wanted = was.as_ref().is_some_and(|n| n.class == SourceClass::Wanted) && now.as_ref().is_none_or(|n| n.class != SourceClass::Wanted);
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
                self.set_member(rid, u, own.map(|own| Member { own, ..m }), now.is_none(), moved);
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
        let Some(r) = self.record_on(conn) else { return };
        if !r.found {
            return self.begin_round(ctx, conn, 1);
        }
        let units: Vec<Unit> = self.set.log.range(r.told + 1..).map(|x| *x.1).collect();
        let (names, actors) = (r.owing.clone(), r.actors.clone());
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.share = Sharing { units: units.into_iter().collect(), names, stated_as: actors, again: true, own_found: true, ..Sharing::default() };
        self.all_logs(conn);
    }

    /// Every log that may go on `conn` is judged.
    fn all_logs(&mut self, conn: ConnId) {
        let Some(r) = self.record_on(conn) else { return };
        let mut logs: BTreeSet<Unit> = r.logs.keys().copied().collect();
        for s in r.members.keys().filter(|s| s.kind != UnitKind::Log) {
            logs.extend(self.set.log_on.get(&s.tid).into_iter().flatten());
        }
        if let Some(c) = self.conns.get_mut(&conn) {
            c.share.logs.extend(logs);
        }
    }

    /// The units this side may name to a peer served as `actors`, as reader or store.
    fn listable(&self, actors: &BTreeMap<Actor, Role>) -> Vec<Unit> {
        let all: BTreeSet<Unit> = actors.keys().filter_map(|a| self.set.by_actor.get(a)).flatten().copied().collect();
        all.into_iter().filter(|s| named_to(self.set.naming.get(s), s, actors).is_some_and(|c| c != SourceClass::Wanted)).collect()
    }

    /// Begins round `round`: this side's size goes.
    fn begin_round(&mut self, ctx: &mut Ctx, conn: ConnId, round: u64) {
        let Some(c) = self.conns.get(&conn) else { return };
        let own = self.listable(&c.actors);
        let upto = self.set.end;
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let n = own.len() as u64;
        (c.share.round, c.share.own, c.share.upto, c.share.peer, c.share.own_found) = (round, own, upto, None, false);
        c.share.seen.clear();
        c.share.listed = 0;
        c.share.stated_as = c.actors.clone();
        if let Some(rid) = c.rec
            && let Some(r) = self.records.get_mut(&rid)
            && std::mem::replace(&mut r.found, false)
        {
            self.dirty(rid).core = true;
        }
        // wanted things are in no list; stated first, the peer takes none for refused
        let wants = self.set.wants.iter().map(|t| Unit::thing(*t));
        let wants: Vec<Named> = wants.map(|s| Named::new(s.name(), Some(SourceClass::Wanted))).collect();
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
        if ours > n || ours == n && c.bind.own_challenge > c.bind.peer_challenge {
            return;
        }
        let own = c.share.own.clone();
        let names = own.iter().filter_map(|s| Some(Named::new(s.name(), Some(named_to(self.set.naming.get(s), s, &self.conns.get(&conn)?.actors)?)))).collect();
        self.send_pages(ctx, conn, names, Some(round));
    }

    /// Sends `names` as a round's list (one page at least) or as names.
    fn send_pages(&mut self, ctx: &mut Ctx, conn: ConnId, names: Vec<Named>, list: Option<u64>) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let mut pages: Vec<Vec<Named>> = vec![Vec::new()];
        let mut size = 0;
        for n in names {
            size += 48 + 34 * n.fors.len();
            match pages.last_mut() {
                Some(p) if p.len() < MAX_UNITS && size <= REPLY_BUDGET => p.push(n),
                _ => {
                    size = 48 + 34 * n.fors.len();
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
                c.share.pages.push_back(Sent { list: list.map(|r| (r, i == last)), names, ack: None });
            }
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
        let mut units = std::mem::take(&mut c.share.units);
        if std::mem::take(&mut c.share.again) {
            let (was, now) = (&c.share.stated_as, &c.actors);
            let came_or_went = was.iter().filter(|(a, r)| now.get(a) != Some(r)).chain(now.iter().filter(|(a, r)| was.get(a) != Some(r)));
            for s in came_or_went.filter_map(|(a, _)| self.set.by_actor.get(a)).flatten() {
                let n = self.set.naming.get(s);
                if named_to(n, s, was) != named_to(n, s, now) {
                    units.insert(*s);
                }
            }
        }
        let stated = c.actors.clone();
        c.share.stated_as = stated.clone();
        let mut owed = std::mem::take(&mut c.share.names);
        // a name owed whose unit this side still names, or follows as a log, is judged with the rest
        owed.retain(|name| {
            let (kind, address) = split(name);
            let Some(s) = self.set.thing_at(&address).map(|t| unit_of(kind, t)).filter(|s| self.set.naming.get(s).is_some()) else { return true };
            if kind < 2 {
                units.insert(s);
            } else if let Some(c) = self.conns.get_mut(&conn) {
                c.share.logs.insert(s);
            }
            false
        });
        let (mut gone, mut named): (Vec<Named>, Vec<Named>) = (owed.into_iter().map(|n| Named::new(n, None)).collect(), Vec::new());
        for s in units {
            if let Some(own) = self.own(rid, &s) {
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
        // logs last: each for things shared by then
        let logs = self.conns.get_mut(&conn).map(|c| std::mem::take(&mut c.share.logs)).unwrap_or_default();
        for s in logs {
            let fors = self.log_fors(rid, &s);
            let Some(r) = self.records.get_mut(&rid) else { return };
            let owing = r.owing.contains(&s.name());
            let was = r.logs.get(&s).cloned().unwrap_or_default();
            if was != fors {
                match fors.is_empty() {
                    true => drop(r.logs.remove(&s)),
                    false => drop(r.logs.insert(s, fors.clone())),
                }
                self.dirty(rid).logs.insert(s);
            }
            if fors.is_empty() && (owing || !was.is_empty()) {
                gone.push(Named::new(s.name(), None));
            } else if !fors.is_empty() && (owing || was != fors) {
                named.push(self.log_named(&s, &fors));
            }
            self.judge_log(rid, s, moved);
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

    fn told(&mut self, rid: RecordId, (at, actors): (u64, BTreeMap<Actor, Role>)) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        if (r.told, &r.actors) != (at, &actors) {
            (r.told, r.actors) = (at, actors);
            self.dirty(rid).core = true;
        }
    }

    fn log_named(&self, s: &Unit, fors: &BTreeSet<Tid>) -> Named {
        let mut fors: Vec<[u8; 32]> = fors.iter().map(|t| split(&Unit::thing(*t).name()).1).collect();
        fors.sort();
        Named { unit: s.name(), class: Some(SourceClass::Follower), fors }
    }

    // ---- what the peer states ----

    pub(super) fn units(&mut self, ctx: &mut Ctx, conn: ConnId, p: Page, moved: &mut Vec<Moved>) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        if let Some(at) = p.at {
            self.peer_gave(rid, at);
        }
        match p.kind {
            UnitsKind::Size => self.sized(ctx, conn, p.n, p.round),
            UnitsKind::Answer => self.page_answered(ctx, conn, p.units, moved),
            UnitsKind::List | UnitsKind::Name => {
                let list = p.kind == UnitsKind::List;
                let counts = !list || self.conns.get(&conn).is_some_and(|c| c.share.round == p.round && !c.share.own_found);
                let mut answer = Vec::new();
                if counts {
                    for n in &p.units {
                        self.peer_names(ctx, conn, rid, n, &mut answer, moved);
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
    fn peer_names(&mut self, ctx: &mut Ctx, conn: ConnId, rid: RecordId, n: &Named, answer: &mut Vec<Named>, moved: &mut Vec<Moved>) {
        let (kind, address) = split(&n.unit);
        if kind == 2 {
            self.peer_log(ctx, rid, n);
            let Some(s) = self.set.thing_at(&address).map(Unit::log) else { return };
            self.judge_log(rid, s, moved);
            let fors = self.log_fors(rid, &s);
            if n.class.is_some() && !fors.is_empty() {
                answer.push(self.log_named(&s, &fors));
                if let Some(r) = self.records.get_mut(&rid)
                    && r.logs.get(&s) != Some(&fors)
                {
                    r.logs.insert(s, fors);
                    self.dirty(rid).logs.insert(s);
                }
                self.judge_log(rid, s, moved);
            }
            return;
        }
        self.asks(rid, n.unit, n.class);
        // a thing not held, nor wanted: as it is answered wherever nothing is known of it
        let Some(t) = self.set.thing_at(&address) else { return };
        let s = unit_of(kind, t);
        // what it shared as wanted ends with any other statement of the thing
        if kind == 0 && n.class != Some(SourceClass::Wanted) {
            for u in [Unit::thing(t), Unit::kept(t)] {
                if self.records.get(&rid).and_then(|r| r.members.get(&u)).is_some_and(|m| m.class == SourceClass::Wanted) {
                    self.set_member(rid, u, None, false, moved);
                }
            }
        }
        let Some(class) = n.class else {
            return self.set_member(rid, s, None, false, moved);
        };
        match self.fitting(rid, s, class) {
            Some((u, own)) => {
                self.set_member(rid, u, Some(Member { class, own }), false, moved);
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.share.seen.insert(u);
                }
                answer.push(match own {
                    SourceClass::Wanted => Named::new(Unit::thing(t).name(), Some(own)),
                    _ => Named::new(u.name(), Some(own)),
                });
            }
            None => {
                self.set_member(rid, s, None, false, moved);
                let role = self.actors_of(rid).and_then(|a| role_of(self.set.naming.get(&Unit::thing(t))?, a));
                if role < Some(osis_base::Role::Read)
                    && let Some(c) = self.conns.get_mut(&conn)
                {
                    c.show.ended(t);
                }
            }
        }
    }

    /// The peer states `name` as `class`: kept where it asks for what this node would hold for it alone.
    fn asks(&mut self, rid: RecordId, name: UnitName, class: Option<SourceClass>) {
        let on = matches!(class, Some(SourceClass::Store | SourceClass::Wanted));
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
        if let Some(t) = self.set.thing_at(&address) {
            self.founds_due.insert(t);
            [Unit::thing(t), Unit::kept(t)].iter().for_each(|s| self.stamps.peers.wrote(s, true));
        }
    }

    /// What `rid`'s peer asks for is looked at again: its record is in memory again, or its role may have moved.
    pub(super) fn asked_again(&mut self, rid: RecordId) {
        let asks = self.records.get(&rid).into_iter().flat_map(|r| &r.asks);
        self.founds_due.extend(asks.filter_map(|n| self.set.thing_at(&split(n).1)).collect::<Vec<_>>());
    }

    /// The unit this side shares with a peer naming `s` as `class`, and its own class there.
    fn fitting(&self, rid: RecordId, s: Unit, class: SourceClass) -> Option<(Unit, SourceClass)> {
        if self.set.wanted(&s.tid) {
            return fits(&s, SourceClass::Wanted, class).then_some((s, SourceClass::Wanted));
        }
        let units = if class == SourceClass::Wanted { vec![s, Unit::kept(s.tid)] } else { vec![s] };
        units.into_iter().find_map(|u| self.own(rid, &u).filter(|own| fits(&u, *own, class)).map(|own| (u, own)))
    }

    /// The peer names a log for things, or for none.
    fn peer_log(&mut self, ctx: &mut Ctx, rid: RecordId, n: &Named) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let now: BTreeSet<[u8; 32]> = n.fors.iter().copied().collect();
        let was = if now.is_empty() { r.logs_said.remove(&n.unit) } else { r.logs_said.insert(n.unit, now.clone()) };
        if was.unwrap_or_default() != now {
            self.dirty(rid).logs_said.insert(n.unit);
        }
        if let Some(s) = self.set.thing_at(&split(&n.unit).1).map(Unit::log).filter(|s| self.set.naming.get(s).is_some()) {
            self.hear_log(ctx, rid, &s);
        }
    }

    /// Log S is followed here from now on: what peers named it for before counts.
    fn hear_logs(&mut self, ctx: &mut Ctx, s: &Unit) {
        let name = s.name();
        let on: Vec<RecordId> = self.conns.values().filter_map(|c| c.rec).filter(|r| self.records.get(r).is_some_and(|r| r.logs_said.contains_key(&name))).collect();
        on.into_iter().for_each(|r| self.hear_log(ctx, r, s));
    }

    /// What the peer named log S for, of the things it shares, is what this node may name it for to others.
    ///
    /// Invariant: the peer's word shows nothing to anyone but those it shares the thing with, as its own
    /// naming would.
    fn hear_log(&mut self, ctx: &mut Ctx, rid: RecordId, s: &Unit) {
        let said: Vec<Tid> = self.log_said(rid, s);
        for t in said {
            let r = ctx.holds.log_named(s.tid, t);
            self.ok(r);
        }
    }

    /// The things shared with `rid`'s peer that it names log S for.
    fn log_said(&self, rid: RecordId, s: &Unit) -> Vec<Tid> {
        let said = self.records.get(&rid).and_then(|r| r.logs_said.get(&s.name()));
        said.into_iter().flatten().filter_map(|a| self.set.thing_at(a)).filter(|t| self.shares(rid, t)).collect()
    }

    /// Log S is shared while each side names it for a thing the two share.
    fn judge_log(&mut self, rid: RecordId, s: Unit, moved: &mut Vec<Moved>) {
        let both = !self.log_said(rid, &s).is_empty() && self.records.get(&rid).is_some_and(|r| r.logs.contains_key(&s)) && !self.log_fors(rid, &s).is_empty();
        let m = Member { class: SourceClass::Follower, own: SourceClass::Follower };
        self.set_member(rid, s, both.then_some(m), false, moved);
    }

    /// The answer to the oldest page out.
    fn page_answered(&mut self, ctx: &mut Ctx, conn: ConnId, answer: Vec<Named>, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let (Some(page), Some(rid)) = (c.share.pages.pop_front(), c.rec) else { return };
        c.share.answers += 1;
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
                let mut thing = n.unit;
                thing.0[0] = 0;
                self.asks(rid, thing, of(0));
                if kind == 1 {
                    self.asks(rid, n.unit, of(1));
                }
            }
            let Some(t) = self.set.thing_at(&address) else { continue };
            if kind == 2 {
                let heard = theirs.iter().find(|x| x.unit == n.unit).cloned();
                self.peer_log(ctx, rid, &heard.unwrap_or(Named::new(n.unit, None)));
                self.judge_log(rid, Unit::log(t), moved);
                continue;
            }
            if n.class == Some(SourceClass::Wanted) {
                for u in [Unit::thing(t), Unit::kept(t)] {
                    let class = theirs.iter().find(|x| x.unit == u.name()).and_then(|x| x.class);
                    let fit = class.filter(|c| self.set.wanted(&t) && fits(&u, SourceClass::Wanted, *c));
                    self.set_member(rid, u, fit.map(|class| Member { class, own: SourceClass::Wanted }), false, moved);
                }
                continue;
            }
            let s = unit_of(kind, t);
            self.stamps.peers.wrote(&s, true);
            let class = theirs.iter().find(|x| x.unit == n.unit || x.class == Some(SourceClass::Wanted)).and_then(|x| x.class);
            let own = self.own(rid, &s);
            let now = own.zip(class).filter(|(o, c)| fits(&s, *o, *c)).map(|(own, class)| Member { class, own });
            if n.class.is_some() && own.is_some() && now.is_none() && class.is_none()
                && let Some(c) = self.conns.get_mut(&conn)
            {
                c.show.refused(t);
            }
            if !self.set.wanted(&t) {
                self.set_member(rid, s, now, false, moved);
            }
        }
        if let Some(ack) = page.ack {
            self.told(rid, ack);
        }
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
        if let Some(r) = self.records.get_mut(&rid) {
            r.found = true;
            self.dirty(rid).core = true;
            let stale: Vec<Unit> = match listed {
                true => self.records.get(&rid).into_iter().flat_map(|r| r.members.iter()).filter(|(s, m)| s.kind != UnitKind::Log && m.own != SourceClass::Wanted && m.class != SourceClass::Wanted && !seen.contains(s)).map(|x| *x.0).collect(),
                false => Vec::new(),
            };
            for s in stale {
                self.set_member(rid, s, None, false, moved);
            }
        }
        self.told(rid, (upto, as_of));
        self.stamps.peers.wrote("conns", true);
        self.all_logs(conn);
    }

    // ---- the shared set ----

    /// S is shared with `rid`'s peer no more; whether it was.
    fn unshare(&mut self, rid: RecordId, s: Unit, moved: &mut Vec<Moved>) -> bool {
        let was = self.records.get(&rid).is_some_and(|r| r.members.contains_key(&s));
        self.set_member(rid, s, None, false, moved);
        was
    }

    /// S is shared as `now` with record `rid`'s peer. `forgot`: this node holds it no more.
    pub(super) fn set_member(&mut self, rid: RecordId, s: Unit, now: Option<Member>, forgot: bool, moved: &mut Vec<Moved>) {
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
        osis_base::trace::note(|| format!("opens: {s:?} on {conn:?}: {was:?} -> {now:?}"));
        self.dirty(rid).members.insert(s);
        self.stamps.record_members.wrote(&(src, s), now.is_some());
        self.stamps.peers.wrote(&s, true);
        if was.is_none() != now.is_none() {
            self.share_index(s, rid, now.is_some());
        }
        if s.is_kept() {
            self.founds_due.insert(s.tid);
        }
        let Some(conn) = conn else {
            match now {
                None => moved.push(Moved::Gone(rid, s)),
                // the modules learn it as a connection takes the record
                Some(_) => {
                    if let Some(r) = self.records.get_mut(&rid) {
                        r.followed = false;
                    }
                }
            }
            return;
        };
        self.stamps.members.wrote(&(conn, s), now.is_some());
        let Some(c) = self.conns.get_mut(&conn) else { return };
        if was.is_some() {
            let reported = c.reported.get(&s).map(|(p, _)| *p);
            c.reported.forget(&s);
            self.stamps.reports.wrote(&conn, true);
            moved.push(Moved::Left(conn, s, LeftAt { src, reported, forgot }));
        }
        if now.is_some() {
            c.reported.opened(s);
            moved.push(Moved::Joined(conn, s));
        }
        if s.kind != UnitKind::Log {
            let logs = self.records.get(&rid).filter(|_| now.is_none()).into_iter().flat_map(|r| r.logs.keys());
            c.share.logs.extend(self.set.log_on.get(&s.tid).into_iter().flatten().chain(logs).copied());
        }
    }

    // ---- kept units at readers ----

    /// Whether this node holds T's kept unit while reading T (spec/sync-set.md §2): for a peer with a role on T
    /// that keeps it in a blind store, or wants T with no role to read it.
    fn founds(&self, t: &Tid) -> bool {
        let (s, u) = (Unit::kept(*t), Unit::thing(*t));
        let (kept, thing) = (s.name(), u.name());
        self.set.reads(t) && self.askers.get(&split(&kept).1).into_iter().flatten().any(|rid| {
            let Some((r, role)) = self.records.get(rid).zip(self.actors_of(*rid).and_then(|a| role_of(self.set.naming.get(&u)?, a))) else { return false };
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
