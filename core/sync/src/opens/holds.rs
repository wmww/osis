//! What opens reads of its node: the engine's answers on keys, proofs and rosters, and what of them may have
//! moved. Opens never asks how an answer comes about.

use crate::types::{ConnId, Cx, FromEngine, Holding, Result, SourceClass, Unit, class_of};
use osis_base::memo::{Effects, Feed};
use osis_base::{Actor, CommitId, KeyId, Role, Tid, Value};
use osis_blob::{Certificates, UnitKind};
use osis_crypto::{KeyProof, NodeRng};
use osis_engine::sync::Proven;
use osis_proto::ChallengeSet;
use std::collections::{BTreeMap, BTreeSet};

/// As what this side may name a unit, and to whom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Naming {
    pub class: SourceClass,
    /// The actors its thing's roster gives a role, with it. Of a wanted thing, the public alone: it is named
    /// to anyone.
    pub to: BTreeMap<Actor, Role>,
    /// Of a log, the things it may be named for.
    pub fors: BTreeSet<Tid>,
}

impl Naming {
    /// What the held-set log keeps of it.
    pub fn digest(&self) -> [u8; 32] {
        let mut b = vec![self.class as u8];
        for (a, r) in &self.to {
            match a {
                Actor::Thing(t) => b.extend([&[0], t.as_bytes().as_slice()].concat()),
                Actor::Key(k) => b.extend([&[1], k.0.as_slice()].concat()),
            }
            b.push(*r as u8);
        }
        osis_base::hash::hash(&b)
    }
}

/// A challenge to send: its sets, and per set the mark of its keys with the one answer that shows them held.
pub struct Asked {
    pub sets: Vec<ChallengeSet>,
    pub want: Vec<([u8; 32], [u8; 32])>,
}

/// What may have moved since the last look; the first names everything.
#[derive(Default)]
pub struct Due {
    /// Units this node syncs, follows or wants, or did.
    pub units: BTreeSet<Unit>,
    /// Actors this node reads, each with a mark of the keys it opens; none: read no more.
    pub reads: Vec<(Tid, Option<[u8; 32]>)>,
    /// Actors this node came to know, or knows no more.
    pub known: Vec<(Tid, bool)>,
    /// Known actors whose current keys moved.
    pub keys: BTreeSet<Tid>,
    /// Connections whose peer may be served as other actors.
    pub peers: BTreeSet<ConnId>,
    /// Things on which this node's own role ended, by what write, or stands again.
    pub lost: Vec<(Tid, Option<CommitId>)>,
}

impl Due {
    pub fn is_empty(&self) -> bool {
        self.units.is_empty() && self.reads.is_empty() && self.known.is_empty() && self.keys.is_empty() && self.peers.is_empty() && self.lost.is_empty()
    }
}

pub trait Holds {
    fn rng(&mut self) -> &mut dyn NodeRng;
    fn due(&mut self) -> Due;
    fn naming(&mut self, s: &Unit) -> Option<Naming>;

    /// What a connection's signed proofs prove, their evidence taken.
    fn proved(&mut self, p: &crate::session::Proven) -> Proven;
    /// The actors a peer that proved `p` is served as, each with the most it gets by one.
    fn actors(&mut self, p: &Proven) -> BTreeMap<Actor, Role>;
    /// `due.peers` names `conn` as `actors` of `p` may move; none: no more.
    fn follow(&mut self, conn: ConnId, p: Option<Proven>);
    /// The marks of the sets of keys a peer reading `m` may show it opens, one per side.
    fn marks(&mut self, m: &Tid) -> Vec<[u8; 32]>;
    fn challenge(&mut self, m: &Tid, by: &KeyProof<'_>) -> Option<Asked>;
    fn answer(&mut self, m: &Tid, by: &KeyProof<'_>, sets: &[ChallengeSet]) -> Option<(u64, [u8; 32])>;

    /// The write by which the role `p` gave on `t` ended, where one did and none stands.
    fn ended(&mut self, t: &Tid, p: &Proven) -> Option<CommitId>;
    /// The role commits of `t` that give this node its role.
    fn given(&mut self, t: &Tid) -> BTreeSet<CommitId>;
    /// Held role commits as another is shown them, each after those it names.
    fn shown(&mut self, seeds: &BTreeSet<CommitId>) -> Certificates;
    /// Takes role commits a peer showed.
    fn take(&mut self, shown: &Certificates) -> Result<()>;
    /// A peer named actor `m`'s log for `t`.
    fn log_named(&mut self, m: Tid, t: Tid) -> Result<()>;
}

/// The actors this node reads, each with a mark of the keys it opens, and those it knows.
type ActorsNow = (BTreeMap<Tid, [u8; 32]>, BTreeSet<Tid>);

/// What of the node opens follows: a step settles only the keys whose reads moved.
#[derive(Clone)]
pub struct Fx {
    set: crate::set::SyncsFollow,
    wanted: Option<[Feed<Tid>; 2]>,
    wants: Effects<Tid, bool>,
    units: Effects<Unit, Option<Naming>>,
    actors: Effects<(), ActorsNow>,
    keys: Effects<Tid, Vec<[u8; 32]>>,
    proven: BTreeMap<ConnId, Proven>,
    peers: Effects<ConnId, BTreeMap<Actor, Role>>,
    lost: Effects<Tid, Option<CommitId>>,
}

impl Default for Fx {
    fn default() -> Fx {
        let mut actors = Effects::new("opens: actors read and known");
        actors.want(());
        Fx {
            set: Default::default(),
            wanted: None,
            wants: Effects::new("opens: wanted"),
            units: Effects::new("opens: units"),
            actors,
            keys: Effects::new("opens: actor keys"),
            proven: BTreeMap::new(),
            peers: Effects::new("opens: peers' actors"),
            lost: Effects::new("opens: own roles ended"),
        }
    }
}

impl std::fmt::Debug for Fx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fx")
    }
}

/// The product's `Holds`.
pub struct NodeHolds<'a, 'c> {
    pub cx: &'a mut Cx<'c>,
    pub fx: &'a mut Fx,
}

fn mark(keys: impl IntoIterator<Item = KeyId>) -> [u8; 32] {
    osis_base::hash::hash(&keys.into_iter().flat_map(|k| k.0).collect::<Vec<u8>>())
}

fn naming(cx: &Cx, s: &Unit) -> Option<Naming> {
    let of = |class| Naming { class, to: BTreeMap::new(), fors: BTreeSet::new() };
    match cx.store.synced(s).filter(|h| *h != Holding::Wanted) {
        Some(h) if s.kind == UnitKind::Log => Some(Naming { fors: cx.engine.log_for(&s.tid), ..of(class_of(h)) }),
        Some(h) => Some(Naming { to: cx.engine.served(&s.tid), ..of(class_of(h)) }),
        None if s.kind == UnitKind::Thing && cx.engine.wants(&s.tid) => Some(Naming { to: BTreeMap::from([(Actor::PUBLIC, Role::Sync)]), ..of(SourceClass::Wanted) }),
        None => None,
    }
}

impl Holds for NodeHolds<'_, '_> {
    fn rng(&mut self) -> &mut dyn NodeRng {
        &mut *self.cx.rng
    }

    fn due(&mut self) -> Due {
        let (cx, fx) = (&mut *self.cx, &mut *self.fx);
        let mut out = Due::default();
        let moved = fx.set.settle(cx.store);
        for (s, ..) in moved {
            fx.units.want(s);
            if s.kind != UnitKind::Log {
                fx.lost.want(s.tid);
            }
        }
        let wanted: Vec<Tid> = match &mut fx.wanted {
            Some(fs) => fs.iter_mut().flat_map(|f| f.added()).collect(),
            None => {
                fx.wanted = Some(cx.engine.wanted_feed());
                cx.engine.wanted()
            }
        };
        wanted.into_iter().for_each(|t| fx.wants.want(t));
        for t in fx.wants.due() {
            if let Some((_, on)) = fx.wants.settle(&t, || cx.engine.wants(&t)) {
                fx.units.want(Unit::thing(t));
                if !on {
                    fx.wants.unwant(&t);
                }
            }
        }
        for s in fx.units.due() {
            if let Some((was, now)) = fx.units.settle(&s, || naming(cx, &s)) {
                if now.is_none() {
                    fx.units.unwant(&s);
                }
                if was.is_some() || now.is_some() {
                    out.units.insert(s);
                }
            }
        }
        for () in fx.actors.due() {
            let now = || {
                let known = cx.engine.actors_known();
                (cx.engine.actors_read(), known)
            };
            let Some((was, (reads, known))) = fx.actors.settle(&(), now) else { continue };
            let (r, k) = was.unwrap_or_default();
            out.reads.extend(reads.iter().filter(|(m, x)| r.get(m) != Some(x)).map(|(m, x)| (*m, Some(*x))));
            out.reads.extend(r.keys().filter(|m| !reads.contains_key(m)).map(|m| (*m, None)));
            for m in known.difference(&k) {
                out.known.push((*m, true));
                fx.keys.want(*m);
            }
            for m in k.difference(&known) {
                out.known.push((*m, false));
                fx.keys.unwant(m);
            }
        }
        for m in fx.keys.due() {
            if fx.keys.settle(&m, || cx.engine.challenge_keys(&m).iter().map(|s| mark(s.iter().map(|x| x.0))).collect()).is_some() {
                out.keys.insert(m);
            }
        }
        for c in fx.peers.due() {
            let p = fx.proven.get(&c).cloned().unwrap_or_default();
            if fx.peers.settle(&c, || cx.engine.peer_actors(&p)).is_some() {
                out.peers.insert(c);
            }
        }
        for t in fx.lost.due() {
            let held = || [Unit::thing(t), Unit::kept(t)].iter().any(|s| cx.store.synced(s).is_some_and(|h| h != Holding::Wanted));
            if let Some((was, now)) = fx.lost.settle(&t, || if held() { cx.engine.own_role_ended(&t) } else { None }) {
                if was.flatten().is_some() || now.is_some() {
                    out.lost.push((t, now));
                }
                if !held() {
                    fx.lost.unwant(&t);
                }
            }
        }
        out
    }

    fn naming(&mut self, s: &Unit) -> Option<Naming> {
        self.fx.units.value(s).flatten()
    }

    fn proved(&mut self, p: &crate::session::Proven) -> Proven {
        // evidence that is bad or cannot be judged gives nothing; a store failure closes the node
        let r = self.take(&p.copies);
        crate::types::OrFail::or_fail(r, self.cx.engine, self.cx.store);
        p.signed.clone()
    }

    fn actors(&mut self, p: &Proven) -> BTreeMap<Actor, Role> {
        self.cx.engine.peer_actors(p)
    }

    fn follow(&mut self, conn: ConnId, p: Option<Proven>) {
        if p.as_ref() == self.fx.proven.get(&conn) {
            return;
        }
        self.fx.peers.unwant(&conn);
        match p {
            Some(p) => {
                self.fx.proven.insert(conn, p);
                self.fx.peers.want(conn);
            }
            None => drop(self.fx.proven.remove(&conn)),
        }
    }

    fn marks(&mut self, m: &Tid) -> Vec<[u8; 32]> {
        self.cx.engine.challenge_keys(m).iter().map(|s| mark(s.iter().map(|x| x.0))).collect()
    }

    fn challenge(&mut self, m: &Tid, by: &KeyProof<'_>) -> Option<Asked> {
        let keys = self.cx.engine.challenge_keys(m);
        let mut out = Asked { sets: Vec::new(), want: Vec::new() };
        for set in &keys {
            let of: Vec<_> = set.iter().map(|(k, p)| (*k, p)).collect();
            // a key nothing seals to is no key of a set: without it the rest would prove too little
            let (sent, mac) = by.challenge(&of, &mut self.cx.rng).ok()?;
            out.sets.push(sent);
            out.want.push((mark(set.iter().map(|x| x.0)), mac));
        }
        (!out.sets.is_empty()).then_some(out)
    }

    fn answer(&mut self, m: &Tid, by: &KeyProof<'_>, sets: &[Vec<(KeyId, Value)>]) -> Option<(u64, [u8; 32])> {
        self.cx.engine.answer_challenge(m, by, sets)
    }

    fn ended(&mut self, t: &Tid, p: &Proven) -> Option<CommitId> {
        self.cx.engine.role_ended(t, p)
    }

    fn given(&mut self, t: &Tid) -> BTreeSet<CommitId> {
        self.cx.engine.role_given_by(t)
    }

    fn shown(&mut self, seeds: &BTreeSet<CommitId>) -> Certificates {
        let r = self.cx.engine.shown(seeds).local();
        crate::types::OrFail::or_fail(r, self.cx.engine, self.cx.store).unwrap_or_default()
    }

    fn take(&mut self, shown: &Certificates) -> Result<()> {
        self.cx.engine.take_shown(shown).local()
    }

    fn log_named(&mut self, m: Tid, t: Tid) -> Result<()> {
        self.cx.engine.log_named(m, t).local()
    }
}
