//! What makes a peer's actors (spec/sync-opens.md §2 Key proof): each side sends the names of the actors it
//! reads, the other challenges it on each it knows, over every key current there on one side of a fork, and
//! takes the proof for as long as those stay current.

use super::{Bind, Conn, Ctx, Due, Opens};
use crate::types::ConnId;
use osis_base::Tid;
use osis_crypto::{KeyProof, actor_name, answers};
use osis_engine::sync::{By, Roles};
use osis_proto::limits::MAX_UNITS;
use osis_proto::{ChallengeSet, Id, Msg};
use std::collections::{BTreeMap, BTreeSet};

/// Where the proof of one actor stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    /// To be challenged.
    Due,
    /// Challenged: per set, the mark of its keys and the one answer that shows them all held. `again`: the
    /// keys moved meanwhile.
    Out { id: Id, want: Vec<([u8; 32], [u8; 32])>, again: bool },
    /// Proven over the keys of this mark.
    Shown([u8; 32]),
    /// Not asked: the peer counts as it by what else it proved (`Holds::actors`).
    Counts,
    /// Out of date, refused or not answered.
    Failed,
}

/// One connection's names and proofs.
#[derive(Clone, Debug, Default)]
pub(super) struct Proofs {
    /// The peer's first names came.
    first: bool,
    /// Each name this side sent, and the mark it last sent of each actor.
    sent: BTreeMap<[u8; 32], Tid>,
    marks: BTreeMap<Tid, [u8; 32]>,
    /// The names the peer would give the actors known here, once it sent some.
    ours: BTreeMap<[u8; 32], Tid>,
    /// The peer's names of actors not known here.
    unknown: BTreeSet<[u8; 32]>,
    asks: BTreeMap<Tid, Ask>,
    /// What the peer is served as is to be read again.
    pub(super) moved: bool,
    /// This side said it reads no actor.
    told_none: bool,
    /// Whether the connection ran when last looked at.
    pub(super) ran: bool,
}

impl Proofs {
    /// Whether the peer owes a proof: until it answers, neither what it may be served nor that it may not is
    /// known.
    pub(super) fn owed(&self) -> bool {
        !self.first || self.asks.values().any(|a| matches!(a, Ask::Due | Ask::Out { .. }))
    }

    pub(super) fn unheard(&self) -> bool {
        !self.first
    }
}

/// The node's side: the actors it reads and those it knows.
#[derive(Clone, Debug, Default)]
pub(super) struct Prover {
    reads: BTreeMap<Tid, [u8; 32]>,
    known: BTreeSet<Tid>,
    moves: u64,
}

impl Prover {
    /// How often what this node can prove moved.
    pub(super) fn moves(&self) -> u64 {
        self.moves
    }
}

impl Bind {
    /// What a challenge on `m` is bound to, made by this side or the peer.
    fn proof<'a>(&'a self, m: &'a Tid, own: bool) -> KeyProof<'a> {
        let (d, l) = if self.dialer { (&self.own_challenge, &self.peer_challenge) } else { (&self.peer_challenge, &self.own_challenge) };
        KeyProof { by_listener: own != self.dialer, actor: m, dialer_challenge: d, listener_challenge: l, listener_key: &self.listener_key }
    }
}

/// `M` is known here: challenged where the peer named it.
fn recognize(c: &mut Conn, m: Tid) {
    let name = actor_name(&m, &c.bind.own_challenge);
    c.prove.ours.insert(name, m);
    if c.prove.unknown.remove(&name) {
        c.prove.asks.insert(m, Ask::Due);
    }
}

impl Opens {
    /// What the node reads and knows moved, and the keys a proof rests on.
    pub(super) fn prover_due(&mut self, ctx: &mut Ctx, due: &Due) {
        for (m, mark) in &due.reads {
            match mark {
                Some(k) => drop(self.prover.reads.insert(*m, *k)),
                None => drop(self.prover.reads.remove(m)),
            }
            self.prover.moves += 1;
        }
        if !due.reads.is_empty() {
            let conns: Vec<ConnId> = self.conns.keys().copied().collect();
            conns.into_iter().for_each(|c| self.send_names(ctx, c));
        }
        for (m, on) in &due.known {
            if *on {
                self.prover.known.insert(*m);
                self.conns.values_mut().filter(|c| c.prove.first).for_each(|c| recognize(c, *m));
            } else {
                self.prover.known.remove(m);
                for c in self.conns.values_mut() {
                    let name = actor_name(m, &c.bind.own_challenge);
                    c.prove.ours.remove(&name);
                    if c.prove.asks.remove(m).is_some() {
                        c.prove.unknown.insert(name);
                        c.prove.moved |= c.proven.keyed.remove(m).is_some();
                    }
                }
            }
        }
        for m in &due.keys {
            let now = ctx.holds.marks(m);
            for c in self.conns.values_mut() {
                let stands = matches!(c.prove.asks.get(m), Some(Ask::Shown(k)) if now.contains(k));
                match c.prove.asks.get_mut(m) {
                    Some(Ask::Out { again, .. }) => *again = true,
                    // Invariant: a proof stands only while every key it was made over is all there is on one
                    // side: a key one removed holds is current no more once its removal is held here
                    Some(a @ (Ask::Shown(_) | Ask::Failed)) if !stands => *a = Ask::Due,
                    _ => {}
                }
            }
        }
        for c in &due.peers {
            if let Some(c) = self.conns.get_mut(c) {
                c.prove.moved = true;
            }
        }
    }

    /// Names to `conn`'s peer each actor this node reads that it was not named by the keys opened now; the
    /// first time, none too.
    pub(super) fn send_names(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let first = c.prove.marks.is_empty() && c.prove.sent.is_empty();
        let new: Vec<(Tid, [u8; 32])> = self.prover.reads.iter().filter(|(m, k)| c.prove.marks.get(*m) != Some(*k)).map(|(m, k)| (*m, *k)).collect();
        let names: Vec<[u8; 32]> = new.iter().map(|(m, _)| actor_name(m, &c.bind.peer_challenge)).collect();
        c.prove.sent.extend(names.iter().copied().zip(new.iter().map(|x| x.0)));
        c.prove.marks.extend(new);
        if first && names.is_empty() {
            if !std::mem::replace(&mut c.prove.told_none, true) {
                ctx.wire.push(conn, Msg::Actors { names });
            }
            return;
        }
        for page in names.chunks(MAX_UNITS) {
            ctx.wire.push(conn, Msg::Actors { names: page.to_vec() });
        }
    }

    /// The peer's names.
    pub(super) fn heard(&mut self, conn: ConnId, names: Vec<[u8; 32]>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        if !std::mem::replace(&mut c.prove.first, true) {
            for m in &self.prover.known {
                recognize(c, *m);
            }
        }
        for n in names {
            match c.prove.ours.get(&n) {
                // a name again: it opens other keys of it than before
                Some(m) if !matches!(c.prove.asks.get(m), Some(Ask::Out { .. } | Ask::Shown(_) | Ask::Counts)) => drop(c.prove.asks.insert(*m, Ask::Due)),
                Some(_) => {}
                None => drop(c.prove.unknown.insert(n)),
            }
        }
    }

    /// Sends each challenge due on `conn`, then reads what the peer is served as where that moved.
    pub(super) fn challenge(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        // what it counts as by the rest of what it proved
        let open = |a: &Ask| *a == Ask::Due || *a == Ask::Counts && c.prove.moved;
        let open: Vec<Tid> = c.prove.asks.iter().filter(|(_, a)| open(a)).map(|(m, _)| *m).collect();
        let rest = osis_engine::sync::Proven { keyed: c.proven.keyed.iter().filter(|(m, _)| !open.contains(m)).map(|(m, k)| (*m, *k)).collect(), ..c.proven.clone() };
        let counts = if open.is_empty() { Roles::new() } else { ctx.holds.actors(&rest) };
        for m in open {
            if counts.get(&By::Actor(osis_base::Actor::Thing(m))) == Some(&osis_base::Role::Admin) {
                c.prove.moved |= c.proven.keyed.remove(&m).is_some();
                c.prove.moved |= c.prove.asks.insert(m, Ask::Counts) != Some(Ask::Counts);
                continue;
            }
            let now = match ctx.holds.challenge(&m, &c.bind.proof(&m, true)) {
                Some(a) => Ask::Out { id: ctx.wire.request(conn, Msg::Challenge { id: 0, name: actor_name(&m, &c.bind.own_challenge), sets: a.sets }), want: a.want, again: false },
                None => Ask::Failed,
            };
            if now == Ask::Failed {
                c.prove.moved |= c.proven.keyed.remove(&m).is_some();
            }
            c.prove.asks.insert(m, now);
        }
        if !c.prove.owed() && std::mem::take(&mut c.prove.moved) {
            c.actors = ctx.holds.actors(&c.proven);
            ctx.holds.follow(conn, Some(c.proven.clone()));
            c.share.again();
            let rec = c.rec;
            self.stamps.peers.wrote("conns", true);
            if let Some(rid) = rec {
                self.asked_again(rid);
            }
        }
        if let Some(src) = self.source_of(conn) {
            let now = self.agreed(conn);
            if let Some(c) = self.conns.get_mut(&conn)
                && std::mem::replace(&mut c.prove.ran, now) != now
            {
                self.stamps.connected.wrote(&src, true);
            }
        }
    }

    /// The peer's answer to challenge `id`: none, out of date or refused. Whether `id` is one.
    pub(super) fn answered(&mut self, conn: ConnId, id: Id, shown: Option<(u64, [u8; 32])>) -> bool {
        let Some(c) = self.conns.get_mut(&conn) else { return false };
        let Some((m, want, again)) = c.prove.asks.iter().find_map(|(m, a)| match a {
            Ask::Out { id: i, want, again } if *i == id => Some((*m, want.clone(), *again)),
            _ => None,
        }) else {
            return false;
        };
        // Invariant: the answer shows every secret of one set held, so every key current on that side
        let held = shown.and_then(|(i, mac)| want.get(usize::try_from(i).ok()?).filter(|(_, w)| answers(w, &mac)));
        let now = match held {
            Some((k, _)) => {
                c.prove.moved |= c.proven.keyed.insert(m, *k) != Some(*k);
                Ask::Shown(*k)
            }
            None => {
                c.prove.moved |= c.proven.keyed.remove(&m).is_some();
                Ask::Failed
            }
        };
        c.prove.asks.insert(m, if again { Ask::Due } else { now });
        true
    }

    /// The peer's challenge on the actor this side named `name`.
    ///
    /// Invariant: a key is looked up by the actor this side named and the key's ID, never by a name the peer
    /// chose.
    pub(super) fn challenged(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, name: &[u8; 32], sets: &[ChallengeSet]) {
        let shown = self.conns.get(&conn).and_then(|c| {
            let m = c.prove.sent.get(name)?;
            ctx.holds.answer(m, &c.bind.proof(m, false), sets)
        });
        ctx.wire.answer(conn, id, Msg::Answer { id, shown });
    }
}
