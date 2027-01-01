//! What a party whose role ended is told, and a party that refuses one whose role stands (spec/sync-opens.md
//! §6). All of it is role commits, taken as any are: nothing here decides a role.

use super::holds::OwnEnd;
use super::{Conn, Ctx, Due, Opens};
use crate::types::{ConnId, RecordId, SourceClass, Unit};
use osis_base::memo::Stamps;
use osis_base::{CommitId, Tid};
use osis_blob::Certificates;
use osis_proto::Msg;
use osis_proto::limits::REPLY_BUDGET;
use std::collections::{BTreeMap, BTreeSet};

/// One connection's.
#[derive(Clone, Debug, Default)]
pub(super) struct Shows {
    /// The things a role of the peer's may have ended on, to look at; those whose end of this node's own role it is to have;
    /// and the writes the peer has, as either told the other.
    ended: BTreeSet<Tid>,
    own: BTreeSet<Tid>,
    told: BTreeSet<CommitId>,
    /// The things the peer does not name back.
    refused: BTreeSet<Tid>,
    /// Per thing shown on this connection, the digest of the grants shown.
    sent: BTreeMap<Tid, [u8; 32]>,
}

/// The mark of a thing to show whose Show the peer is not known to have.
pub(super) const UNHEARD: [u8; 32] = [0; 32];

impl Shows {
    pub(super) fn ended(&mut self, t: Tid) {
        self.ended.insert(t);
    }

    pub(super) fn refused(&mut self, t: Tid) {
        self.refused.insert(t);
    }
}

/// The ends of this node's own roles, passed on before it lets the thing go.
#[derive(Clone, Debug)]
pub(super) struct Passing {
    ended: BTreeMap<Tid, OwnEnd>,
    /// The things of `ended` of which one with a role there has the writes.
    out: BTreeSet<Tid>,
    /// Per thing as `ended`, `out` or whom it is to go to moves.
    moved: Stamps,
}

impl Default for Passing {
    fn default() -> Passing {
        Passing { ended: BTreeMap::new(), out: BTreeSet::new(), moved: Stamps::named("opens: ends passed on") }
    }
}

impl Passing {
    /// The connection ended.
    pub(super) fn closed(&mut self, c: &Conn) {
        c.show.own.iter().for_each(|t| self.moved.wrote(t, true));
    }

    /// The things of which an own self-revoke is still to reach somebody.
    fn owed(&self) -> impl Iterator<Item = &Tid> {
        self.ended.iter().filter(|(t, e)| e.owed && !self.out.contains(*t)).map(|x| x.0)
    }
}

/// `shown` in messages, the records first, each commit after those it names and with what it links: a receiver takes each as it
/// comes. One that links more than a message holds goes without, and is not taken (issues/role-commit-past-a-message.md).
pub(crate) fn pages(shown: Certificates) -> Vec<Certificates> {
    let mut out: Vec<Certificates> = Vec::new();
    let mut pieces: BTreeMap<usize, Vec<Vec<u8>>> = BTreeMap::new();
    for (n, b) in shown.pieces {
        pieces.entry(n).or_default().push(b);
    }
    let mut size = 0;
    // the page that `n` more bytes go in
    let mut page = |out: &mut Vec<Certificates>, n: usize| {
        if out.is_empty() || size + n > REPLY_BUDGET {
            size = 0;
            out.push(Certificates::default());
        }
        size += n;
    };
    for r in shown.records {
        page(&mut out, r.encode().len());
        out.last_mut().into_iter().for_each(|p| p.records.push(r.clone()));
    }
    for (i, c) in shown.commits.into_iter().enumerate() {
        let own = osis_base::cbor::encode(&c).len();
        let mut with = pieces.remove(&i).unwrap_or_default();
        // each beside its place and length
        let linked = with.iter().map(|b| b.len() + 24).sum::<usize>();
        let n = if own + linked <= REPLY_BUDGET { own + linked } else { with.clear(); own };
        page(&mut out, n);
        if let Some(p) = out.last_mut() {
            p.commits.push(c);
            let at = p.commits.len() - 1;
            p.pieces.extend(with.into_iter().map(|b| (at, b)));
        }
    }
    out
}

pub(crate) fn address(s: Unit) -> [u8; 32] {
    super::share::split(&s.name()).1
}

/// Shows `conn`'s peer those of `writes` on `t` it does not have yet, as `say`.
fn tell(ctx: &mut Ctx, conn: ConnId, c: &mut Conn, t: Tid, writes: BTreeSet<CommitId>, say: fn([u8; 32], Certificates) -> Msg) {
    let new: BTreeSet<CommitId> = writes.into_iter().filter(|w| c.show.told.insert(*w)).collect();
    if !new.is_empty() {
        for shown in pages(ctx.holds.shown(&new)) {
            ctx.wire.push(conn, say(address(Unit::Thing(t)), shown));
        }
    }
}

impl Opens {
    /// Tells `conn`'s peer each write that ended its role on a thing it named or was named, and this node's own where it is to
    /// have those.
    pub(super) fn show_ended(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let (ended, own, sides) = (std::mem::take(&mut c.show.ended), std::mem::take(&mut c.show.own), c.sides.clone());
        // nothing of a thing that is not of this side is told of
        let of_side = |t: &Tid| [Unit::Thing(*t), Unit::Kept(*t)].iter().any(|s| self.set.naming(s).is_some_and(|n| n.of_side(&sides)));
        for t in ended.into_iter().filter(of_side) {
            let writes = ctx.holds.ended(&t, &sides.peer);
            tell(ctx, conn, c, t, writes, |address, shown| Msg::Ended { address, shown });
        }
        let mut passed = Vec::new();
        for t in own {
            self.pass.moved.wrote(&t, true);
            if let Some(e) = self.pass.ended.get(&t).filter(|_| of_side(&t)) {
                tell(ctx, conn, c, t, e.writes.clone(), |address, shown| Msg::Show { address, shown });
                passed.push((t, e.writes.clone()));
            }
        }
        // told before, or by the peer, or now: it has them all once it answers what goes after
        passed.retain(|(t, _)| self.pass.owed().any(|x| x == t));
        if !passed.is_empty() {
            self.send_receipt(ctx, conn, Vec::new(), passed);
        }
    }

    /// The peer has the writes by which this node's roles ended.
    pub(super) fn heard_ends(&mut self, rid: RecordId, ends: Vec<(Tid, BTreeSet<CommitId>)>) {
        for (t, writes) in ends {
            if self.pass.ended.get(&t).is_some_and(|e| e.writes == writes) && self.has_role(rid, &t) && self.pass.out.insert(t) {
                self.pass.moved.wrote(&t, true);
            }
        }
    }

    /// Whether T's grants give `rid`'s peer a role by more than the public.
    fn has_role(&self, rid: RecordId, t: &Tid) -> bool {
        let Some(x) = self.sides_of(rid) else { return false };
        [Unit::Thing(*t), Unit::Kept(*t)].iter().filter_map(|s| self.set.naming(s)).any(|n| n.of_side(x) && x.peer.keys().any(|a| !a.actor().is_public() && n.to.contains_key(a)))
    }

    /// Whether record `rid`, sharing nothing, stays in memory: an own self-revoke is to go to its peer.
    pub(super) fn owes_end(&self, rid: RecordId) -> bool {
        self.pass.owed().any(|t| self.has_role(rid, t))
    }

    /// `conn` runs: how this node's own roles ended goes to its peer: each where the two find what they share, else the own
    /// self-revokes that are to reach somebody.
    pub(super) fn pass_on(&mut self, conn: ConnId, finds: bool) {
        let ts: Vec<Tid> = if finds { self.pass.ended.keys().copied().collect() } else { self.pass.owed().copied().collect() };
        ts.iter().for_each(|t| self.passes(conn, t));
    }

    /// `conn`'s peer is told how this node's role on T ended, if it did, where the two share T or its grants name the peer.
    ///
    /// Invariant: whoever else names T hears nothing, as where T is not held.
    pub(super) fn passes(&mut self, conn: ConnId, t: &Tid) {
        let Some(c) = self.conns.get(&conn).filter(|c| c.took() && self.pass.ended.contains_key(t)) else { return };
        let named = |n: &super::Naming| n.of_side(&c.sides) && c.sides.peer.keys().any(|a| !a.actor().is_public() && n.names.contains(a.actor()));
        let to = c.rec.is_some_and(|r| self.shares(r, t)) || [Unit::Thing(*t), Unit::Kept(*t)].iter().filter_map(|s| self.set.naming(s)).any(named);
        if to && let Some(c) = self.conns.get_mut(&conn) {
            c.show.own.insert(*t);
        }
    }

    /// What is due on `conn` of this section, while it runs.
    pub(super) fn show_due(&mut self, ctx: &mut Ctx, conn: ConnId) {
        if !self.agreed(conn) {
            return;
        }
        self.show_ended(ctx, conn);
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let (refused, rid) = (std::mem::take(&mut c.show.refused), c.rec);
        let Some(rid) = rid else { return };
        let mut went = Vec::new();
        for t in refused {
            // told its role ended before the statement that the thing is named no more: shown once it came
            if self.shares(rid, &t) {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.show.refused.insert(t);
                }
                continue;
            }
            if !self.shows(conn, &t) {
                continue;
            }
            // once per grants: a peer that holds no such thing takes nothing of it
            let Some(own) = self.conns.get(&conn).map(|c| c.sides.own.clone()) else { return };
            let given = ctx.holds.given(&t, &own);
            let mark = osis_base::hash::hash(&given.iter().flat_map(|c| c.0).collect::<Vec<u8>>());
            let Some(r) = self.records.get_mut(&rid).filter(|r| !given.is_empty() && r.shown.get(&t) != Some(&mark)) else { continue };
            if self.conns.get_mut(&conn).is_none_or(|c| c.show.sent.insert(t, mark) == Some(mark)) {
                continue;
            }
            r.shown.insert(t, UNHEARD);
            self.dirty(rid).shown.insert(t);
            for shown in pages(ctx.holds.shown(&given)) {
                ctx.wire.push(conn, Msg::Show { address: address(Unit::Thing(t)), shown });
            }
            went.push((t, mark));
        }
        // Invariant: what is shown counts as shown once the peer answered what went after it: a Show lost with its
        // connection goes again on the next
        if !went.is_empty() {
            self.send_receipt(ctx, conn, went, Vec::new());
        }
    }

    /// The peer has what it was shown.
    pub(super) fn heard_shows(&mut self, rid: RecordId, shows: Vec<(Tid, [u8; 32])>) {
        for (t, mark) in shows {
            if let Some(r) = self.records.get_mut(&rid) {
                r.shown.insert(t, mark);
                self.dirty(rid).shown.insert(t);
            }
        }
    }

    /// Whether `conn`'s peer, refusing T, is shown what gives this side its role there: T is held, each side has
    /// a role on it by more than the public, and the two share nothing of it.
    fn shows(&self, conn: ConnId, t: &Tid) -> bool {
        let Some(c) = self.conns.get(&conn) else { return false };
        [Unit::Thing(*t), Unit::Kept(*t)].iter().any(|s| {
            self.set.naming(s).is_some_and(|n| matches!(n.class, SourceClass::Reader | SourceClass::Store) && [&c.sides.own, &c.sides.peer].iter().all(|side| side.keys().any(|a| !a.actor().is_public() && n.to.contains_key(a))))
        }) && !c.rec.is_some_and(|r| self.shares(r, t))
    }

    /// The peer says this node's role on a thing ended, or its actor's keys were replaced: taken as any role commit, and
    /// answered with what gives the role where one stands.
    pub(super) fn told_ended(&mut self, ctx: &mut Ctx, conn: ConnId, address: &[u8; 32], shown: &Certificates) {
        if let Some((c, t)) = self.takes(ctx, conn, address, shown) {
            c.show.refused(t);
        }
    }

    /// The peer shows what gives it a role; answered with what ended that, where it did.
    pub(super) fn told_shown(&mut self, ctx: &mut Ctx, conn: ConnId, address: &[u8; 32], shown: &Certificates) {
        if let Some((c, t)) = self.takes(ctx, conn, address, shown) {
            c.show.ended(t);
            self.passes(conn, &t);
        }
    }

    /// Takes what the peer shows of what is at `address`, where that is known here; the thing it is.
    fn takes(&mut self, ctx: &mut Ctx, conn: ConnId, address: &[u8; 32], shown: &Certificates) -> Option<(&mut Conn, Tid)> {
        let of = self.set.at(address)?;
        let r = ctx.holds.take(shown);
        let took = self.ok(r).unwrap_or_default();
        let c = self.conns.get_mut(&conn)?;
        c.show.told.extend(took);
        Some((c, of.tid()?))
    }

    /// This node's own role ended, or came back.
    pub(super) fn pass_due(&mut self, ctx: &mut Ctx, due: &Due) {
        for (t, end) in &due.lost {
            let was = self.pass.ended.remove(t);
            if was.is_none_or(|w| w.writes != end.writes) {
                self.pass.out.remove(t);
            }
            if !end.writes.is_empty() {
                self.pass.ended.insert(*t, end.clone());
                self.conns.keys().copied().collect::<Vec<_>>().iter().for_each(|c| self.passes(*c, t));
            }
            self.pass.moved.wrote(t, true);
        }
        // whoever is away, and by the thing's grants to hear of it, may share nothing with this node any more
        if due.lost.iter().any(|x| x.1.owed) {
            self.load_all(ctx);
        }
    }

    /// Whether the writes that ended this node's role on T went to every connected peer they are to go to: before, T is not
    /// let go (spec/sync-opens.md §6 Passing it on).
    pub fn passed_on(&self, t: &Tid, writes: &BTreeSet<CommitId>) -> bool {
        self.pass.moved.read(t);
        self.pass.ended.get(t).is_some_and(|e| e.writes == *writes) && !self.conns.values().any(|c| c.took() && c.show.own.contains(t))
    }

    /// Whether the writes that ended this node's role on T, an own self-revoke among them, reached somebody with a role
    /// there; none where nobody with one, connected or with a record, is to have them.
    pub fn end_out(&self, t: &Tid, writes: &BTreeSet<CommitId>) -> Option<bool> {
        self.pass.moved.read(t);
        if self.pass.ended.get(t).is_none_or(|e| e.writes != *writes) {
            return Some(false);
        }
        if self.pass.out.contains(t) {
            return Some(true);
        }
        self.stamps.peers.read("conns");
        self.set.read(&Unit::Thing(*t));
        self.set.read(&Unit::Kept(*t));
        self.records.keys().any(|r| self.has_role(*r, t)).then_some(false)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use osis_base::Value;
    use osis_proto::limits::MAX_MESSAGE;

    // spec/sync-opens.md §6 Show: however much gives a role, each message fits a frame, and the commits go in
    // the order they were in, each after those it names
    #[test]
    fn what_is_shown_goes_in_messages_that_fit() {
        let commit = |n: u64| Value::List(vec![Value::uint(n), Value::bytes(&vec![7; 200_000])]);
        for n in [0, 1, 60] {
            let out = pages(Certificates { commits: (0..n).map(commit).collect(), pieces: (0..n as usize).map(|n| (n, vec![n as u8; 300_000])).collect(), ..Certificates::default() });
            assert!(out.iter().all(|p| !p.commits.is_empty()), "none empty: an empty Show is malformed");
            assert_eq!(out.iter().flat_map(|p| p.commits.clone()).collect::<Vec<_>>(), (0..n).map(commit).collect::<Vec<_>>());
            let with: Vec<(Value, Vec<u8>)> = out.iter().flat_map(|p| p.pieces.iter().map(|(n, b)| (p.commits[*n].clone(), b.clone()))).collect();
            assert_eq!(with, (0..n).map(|n| (commit(n), vec![n as u8; 300_000])).collect::<Vec<_>>(), "each with its commit");
            for shown in out {
                let m = Msg::Show { address: [1; 32], shown };
                assert!(m.encode().len() <= MAX_MESSAGE);
                assert_eq!(Msg::decode(&m.encode()).unwrap(), m);
            }
        }
    }
}
