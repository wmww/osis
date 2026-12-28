//! What a party whose role ended is told, and a party that refuses one whose role stands (spec/sync-opens.md
//! §6). All of it is role commits, taken as any are: nothing here decides a role.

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
    /// The things the peer may have had a role on until a write ended it, to look at; and the writes told.
    ended: BTreeSet<Tid>,
    told: BTreeSet<CommitId>,
    /// The things the peer does not name back.
    refused: BTreeSet<Tid>,
    /// Per thing shown on this connection, the digest of the grants shown.
    sent: BTreeMap<Tid, [u8; 32]>,
    /// The things the peer told this node its role ended on.
    heard: BTreeSet<Tid>,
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
    ended: BTreeMap<Tid, CommitId>,
    /// The peers sharing the thing that were not sent it yet.
    due: BTreeSet<(ConnId, Tid)>,
    /// Per thing as either moves.
    moved: Stamps,
}

impl Default for Passing {
    fn default() -> Passing {
        Passing { ended: BTreeMap::new(), due: BTreeSet::new(), moved: Stamps::named("opens: ends passed on") }
    }
}

impl Passing {
    pub(super) fn closed(&mut self, conn: ConnId) {
        let gone: Vec<(ConnId, Tid)> = self.due.iter().filter(|x| x.0 == conn).copied().collect();
        gone.iter().for_each(|x| self.sent(x));
    }

    /// The write that ended this node's role on `t`.
    pub(super) fn ended(&self, t: &Tid) -> Option<CommitId> {
        self.ended.get(t).copied()
    }

    fn sent(&mut self, x: &(ConnId, Tid)) {
        self.due.remove(x);
        self.moved.wrote(&x.1, true);
    }
}

/// `shown` in messages, each commit after those it names and with what it links: a receiver takes each as it comes.
/// One that links more than a message holds goes without, and is not taken (issues/role-commit-past-a-message.md).
pub(crate) fn pages(shown: Certificates) -> Vec<Certificates> {
    let mut out = vec![Certificates { records: shown.records, ..Certificates::default() }];
    let mut pieces: BTreeMap<usize, Vec<Vec<u8>>> = BTreeMap::new();
    for (n, b) in shown.pieces {
        pieces.entry(n).or_default().push(b);
    }
    let len = |v: &osis_base::Value| osis_base::cbor::encode(v).len();
    // the records of what is shown go first, and no more than a thing named has: small beside a page
    let mut size = out.iter().flat_map(|c| &c.records).map(|r| len(&r.to_value())).sum::<usize>();
    for (i, c) in shown.commits.into_iter().enumerate() {
        let own = len(&c);
        let mut with = pieces.remove(&i).unwrap_or_default();
        // each beside its place and length
        let linked = with.iter().map(|b| b.len() + 24).sum::<usize>();
        let n = if own + linked <= REPLY_BUDGET { own + linked } else { with.clear(); own };
        match out.last_mut() {
            Some(p) if p.commits.is_empty() || size + n <= REPLY_BUDGET => p.commits.push(c),
            _ => {
                size = 0;
                out.push(Certificates { commits: vec![c], ..Certificates::default() });
            }
        }
        if let Some(p) = out.last_mut() {
            let at = p.commits.len().saturating_sub(1);
            p.pieces.extend(with.into_iter().map(|b| (at, b)));
        }
        size += n;
    }
    out.retain(|p| !p.commits.is_empty());
    out
}

pub(crate) fn address(t: &Tid) -> [u8; 32] {
    super::share::split(&Unit::thing(*t).name()).1
}

impl Opens {
    /// Tells `conn`'s peer each write that ended its role on a thing it named or was named, or this node's own there.
    pub(super) fn show_ended(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        for t in std::mem::take(&mut c.show.ended) {
            // nothing of a thing that is not of this side is told of
            if ![Unit::thing(t), Unit::kept(t)].iter().any(|s| self.set.naming(s).is_some_and(|n| n.of_side(&c.sides.own))) {
                continue;
            }
            let ended = ctx.holds.ended(&t, &c.sides.peer);
            let own = self.pass.ended(&t).filter(|w| !c.show.heard.contains(&t) && !ended.contains(w));
            let new: BTreeSet<CommitId> = ended.into_iter().filter(|w| c.show.told.insert(*w)).collect();
            if !new.is_empty() {
                for shown in pages(ctx.holds.shown(&new)) {
                    ctx.wire.push(conn, Msg::Ended { address: address(&t), shown });
                }
            }
            if let Some(own) = own.filter(|w| c.show.told.insert(*w)) {
                for shown in pages(ctx.holds.shown(&BTreeSet::from([own]))) {
                    ctx.wire.push(conn, Msg::Show { address: address(&t), shown });
                }
            }
        }
    }

    /// What is due on `conn` of this section, while it runs.
    pub(super) fn show_due(&mut self, ctx: &mut Ctx, conn: ConnId) {
        if !self.agreed(conn) {
            return;
        }
        self.show_ended(ctx, conn);
        let passing: Vec<Tid> = self.pass.due.iter().filter(|(c, _)| *c == conn).map(|x| x.1).collect();
        for t in passing {
            self.pass.sent(&(conn, t));
            if let Some(write) = self.pass.ended.get(&t).filter(|w| self.conns.get_mut(&conn).is_some_and(|c| c.show.told.insert(**w))) {
                for shown in pages(ctx.holds.shown(&BTreeSet::from([*write]))) {
                    ctx.wire.push(conn, Msg::Show { address: address(&t), shown });
                }
            }
        }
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
                ctx.wire.push(conn, Msg::Show { address: address(&t), shown });
            }
            went.push((t, mark));
        }
        // Invariant: what is shown counts as shown once the peer answered what went after it: a Show lost with its
        // connection goes again on the next
        if !went.is_empty() {
            self.send_receipt(ctx, conn, went);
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
        [Unit::thing(*t), Unit::kept(*t)].iter().any(|s| {
            self.set.naming(s).is_some_and(|n| matches!(n.class, SourceClass::Reader | SourceClass::Store) && [&c.sides.own, &c.sides.peer].iter().all(|side| side.keys().any(|a| !a.actor().is_public() && n.to.contains_key(a))))
        }) && !c.rec.is_some_and(|r| self.shares(r, t))
    }

    /// The peer says this node's role on a thing ended: taken as any role commit, and answered with what gives
    /// the role where one stands.
    pub(super) fn told_ended(&mut self, ctx: &mut Ctx, conn: ConnId, address: &[u8; 32], shown: &Certificates) {
        let Some(t) = self.set.thing_at(address) else { return };
        let r = ctx.holds.take(shown);
        self.ok(r);
        if let Some(c) = self.conns.get_mut(&conn) {
            c.show.refused(t);
            c.show.heard.insert(t);
        }
    }

    /// The peer shows what gives it a role; answered with what ended that, where it did.
    pub(super) fn told_shown(&mut self, ctx: &mut Ctx, conn: ConnId, address: &[u8; 32], shown: &Certificates) {
        let Some(t) = self.set.thing_at(address) else { return };
        let r = ctx.holds.take(shown);
        self.ok(r);
        if let Some(c) = self.conns.get_mut(&conn) {
            c.show.ended(t);
        }
    }

    /// This node's own role ended, or came back.
    pub(super) fn pass_due(&mut self, due: &Due) {
        for (t, write) in &due.lost {
            self.pass.due.retain(|(_, x)| x != t);
            match write {
                Some(w) => {
                    self.pass.ended.insert(*t, *w);
                    let on = |(_, c): &(&ConnId, &Conn)| !c.show.heard.contains(t) && c.rec.is_some_and(|r| self.shares(r, t));
                    let conns: Vec<ConnId> = self.conns.iter().filter(on).map(|x| *x.0).collect();
                    self.pass.due.extend(conns.into_iter().map(|c| (c, *t)));
                }
                None => drop(self.pass.ended.remove(t)),
            }
            self.pass.moved.wrote(t, true);
        }
    }

    /// Whether the write that ended this node's role on T went to every connected peer sharing T: before, T is
    /// not let go (spec/sync-opens.md §6 Passing it on).
    pub fn passed_on(&self, t: &Tid, write: osis_base::CommitId) -> bool {
        self.pass.moved.read(t);
        self.pass.ended.get(t) == Some(&write) && !self.pass.due.iter().any(|(_, x)| x == t)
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
