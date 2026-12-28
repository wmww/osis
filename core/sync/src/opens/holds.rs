//! What opens reads of its node: the engine's answers on keys, proofs and rosters, and what of them may have
//! moved. Opens never asks how an answer comes about.

use crate::types::{ConnId, Cx, FromEngine, Holding, Result, SourceClass, Unit, class_of};
use osis_base::memo::{Effects, Feed};
use osis_base::{CommitId, Tid};
use osis_blob::{Certificates, UnitKind};
use osis_crypto::NodeRng;
use osis_engine::sync::{Proved, Roles};
use std::collections::{BTreeMap, BTreeSet};

/// As what this side may name a unit, and to whom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Naming {
    pub class: SourceClass,
    /// The actors its thing's roster gives a role, with it: of a wanted thing, as far as it is held.
    pub to: Roles,
    /// Of a permissions unit, the things that reach its actor in one step, and whether this node acts through it.
    pub on: BTreeSet<Tid>,
    pub acts: bool,
}

impl Naming {
    /// What the held-set log keeps of it.
    pub fn digest(&self) -> [u8; 32] {
        let mut b = vec![self.class as u8];
        for (a, r) in &self.to {
            let (kind, id) = a.parts();
            b.push(kind);
            b.extend(id);
            b.push(*r as u8);
        }
        osis_base::hash::hash(&b)
    }
}

/// What may have moved since the last look; the first names everything.
#[derive(Default)]
pub struct Due {
    /// Units this node syncs, follows or wants, or did.
    pub units: BTreeSet<Unit>,
    /// Connections whose peer may be served as other actors.
    pub peers: BTreeSet<ConnId>,
    /// Things on which this node's own role ended, by what write, or stands again.
    pub lost: Vec<(Tid, Option<CommitId>)>,
}

impl Due {
    pub fn is_empty(&self) -> bool {
        self.units.is_empty() && self.peers.is_empty() && self.lost.is_empty()
    }
}

pub trait Holds {
    fn rng(&mut self) -> &mut dyn NodeRng;
    fn due(&mut self) -> Due;
    fn naming(&mut self, s: &Unit) -> Option<Naming>;

    /// The actors a peer that proved `p` is served as, each with the most it gets by one.
    fn actors(&mut self, p: &Proved) -> Roles;
    /// `due.peers` names `conn` as `actors` of `p` may move; none: no more.
    fn follow(&mut self, conn: ConnId, p: Option<Proved>);
    /// The writes by which the role `p` gave on `t` ended, where none stands.
    fn ended(&mut self, t: &Tid, p: &Proved) -> BTreeSet<CommitId>;
    /// The role commits of `t` that give this node its role there.
    fn given(&mut self, t: &Tid) -> BTreeSet<CommitId>;
    /// Held role commits as another is shown them, each after those it names.
    fn shown(&mut self, seeds: &BTreeSet<CommitId>) -> Certificates;
    /// Takes role commits a peer showed.
    fn take(&mut self, shown: &Certificates) -> Result<()>;
}

/// What of the node opens follows: a step settles only the keys whose reads moved.
#[derive(Clone)]
pub struct Fx {
    set: crate::set::SyncsFollow,
    wanted: Option<[Feed<Tid>; 3]>,
    wants: Effects<Tid, bool>,
    units: Effects<Unit, Option<Naming>>,
    proven: BTreeMap<ConnId, Proved>,
    peers: Effects<ConnId, Roles>,
    lost: Effects<Tid, Option<CommitId>>,
}

impl Default for Fx {
    fn default() -> Fx {
        Fx {
            set: Default::default(),
            wanted: None,
            wants: Effects::new("opens: wanted"),
            units: Effects::new("opens: units"),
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

fn naming(cx: &mut Cx, s: &Unit) -> Option<Naming> {
    let of = |class| Naming { class, to: BTreeMap::new(), on: BTreeSet::new(), acts: false };
    match cx.store.holding(s).filter(|h| *h != Holding::Wanted) {
        Some(_) if s.kind == UnitKind::Permissions => {
            let on = cx.engine.reached_through(&s.tid).local();
            let on = crate::types::OrFail::or_fail(on, cx.engine, cx.store).unwrap_or_default();
            Some(Naming { on, acts: cx.engine.node_role(&s.tid).is_some(), ..of(SourceClass::Open) })
        }
        Some(h) => Some(Naming { to: cx.engine.served(&s.tid), ..of(class_of(h)) }),
        None if s.kind == UnitKind::Thing && cx.engine.wants(&s.tid) => Some(Naming { to: cx.engine.served(&s.tid), ..of(SourceClass::Wanted) }),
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
        cx.engine.follow_units();
        let moved = fx.set.settle(cx.store);
        for (s, ..) in moved {
            fx.units.want(s);
            if s.kind != UnitKind::Permissions {
                fx.lost.want(s.tid);
                // a thing let go whose strong stands is wanted from here
                fx.wants.want(s.tid);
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
        for c in fx.peers.due() {
            let p = fx.proven.get(&c).cloned().unwrap_or_default();
            if fx.peers.settle(&c, || cx.engine.peer_actors(&p)).is_some() {
                out.peers.insert(c);
            }
        }
        for t in fx.lost.due() {
            let held = || [Unit::thing(t), Unit::kept(t)].iter().any(|s| cx.store.holding(s).is_some_and(|h| h != Holding::Wanted));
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

    fn actors(&mut self, p: &Proved) -> Roles {
        self.cx.engine.peer_actors(p)
    }

    fn follow(&mut self, conn: ConnId, p: Option<Proved>) {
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

    fn ended(&mut self, t: &Tid, p: &Proved) -> BTreeSet<CommitId> {
        self.cx.engine.roles_ended(t, p)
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
}
