//! What opens reads of its node: the engine's answers on keys, proofs and grants, whom its dials and links mean to
//! meet, and what of them may have moved. Opens never asks how an answer comes about.

use crate::driver::dials::Dials;
use crate::redeem::Redemptions;
use crate::session::Binding;
use crate::types::{ConnId, Cx, FromEngine, Holding, RecordId, Result, SourceClass, Unit, class_of};
use osis_base::memo::{Effects, Feed};
use osis_base::{ActorId, CommitId, Role, SignedBy, Tid};
use osis_blob::Certificates;
use osis_crypto::NodeRng;
use osis_engine::Engine;
use osis_engine::sync::{By, Roles, role_in};
use osis_proto::Proof;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

/// A node's name for one of its actors (spec/sync-opens.md §2 Node name).
pub type Name = [u8; 32];

/// The two sides of a connection or a record (spec/sync-opens.md §3 Sides), each the actors of it with the most each
/// gives. The peer's has the public always, and that alone while no proof of its stands; this one's where it shows the public.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    pub own: Roles,
    pub peer: Roles,
}

/// As what this side may name a unit, and to whom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Naming {
    pub class: SourceClass,
    /// The actors its thing's grants give a role, with it: of a wanted thing, as far as it is held.
    pub to: Roles,
    /// The actors its thing's grants name, whether or not they give a role; and its thing's own actors.
    pub names: BTreeSet<ActorId>,
    pub behind: BTreeSet<ActorId>,
    /// Whose side it is of beside those its grants name (spec/sync-opens.md §4 Of a side): the actors on each thing that names it.
    pub wanted_as: BTreeSet<BTreeSet<ActorId>>,
}

impl Naming {
    /// What the held-set log keeps of it.
    pub fn digest(&self) -> [u8; 32] {
        let mut b = vec![self.class as u8];
        for (a, r) in &self.to {
            b.push(u8::from(matches!(a, By::May(_))));
            b.extend(a.actor().as_bytes());
            b.push(*r as u8);
        }
        for x in std::iter::once(&self.names).chain(&self.wanted_as) {
            b.extend((x.len() as u64).to_be_bytes());
            x.iter().for_each(|a| b.extend(a.as_bytes()));
        }
        osis_base::hash::hash(&b)
    }

    /// Whether its thing is of this side of `x` (spec/sync-opens.md §4 Of a side).
    ///
    /// Invariant: a peer that is on no thing which names one the public reads is told nothing of who reads that.
    pub fn of_side(&self, x: &Sides) -> bool {
        let on = |side: &Roles, l: &BTreeSet<ActorId>| side.keys().any(|a| l.contains(a.actor()));
        let wanted = self.class == SourceClass::Wanted;
        on(&x.own, &self.names) || self.wanted_as.iter().any(|l| on(&x.own, l) && (wanted || on(&x.peer, l)))
    }

    /// Whether its thing's grants give `side` a role by more than the public.
    pub fn gives(&self, side: &Roles) -> bool {
        side.keys().any(|a| !a.actor().is_public() && self.to.contains_key(a))
    }

    /// The role its thing's grants give the side `side`.
    pub fn role(&self, side: &Roles) -> Option<Role> {
        role_in(side, &self.to)
    }
}

/// A proof a peer gave, over what its receiver checks it.
#[derive(Clone, Debug)]
pub struct Claim {
    pub proof: Proof,
    binding: Binding,
    by_listener: bool,
    /// Whether its signatures verify, once the keys are known: of every copy.
    verified: Arc<OnceLock<bool>>,
}

impl PartialEq for Claim {
    fn eq(&self, o: &Claim) -> bool {
        self.proof == o.proof
    }
}

impl Claim {
    pub fn new(proof: Proof, binding: Binding, by_listener: bool) -> Claim {
        Claim { proof, binding, by_listener, verified: Arc::default() }
    }

    /// Whether its signatures verify; none while a key it names is not known here.
    fn verifies(&self, engine: &Engine) -> Option<bool> {
        let keys = engine.keys_named(&self.proof.by)?;
        let b = &self.binding;
        let challenge = if self.by_listener { &b.dialer_challenge } else { &b.listener_challenge };
        Some(*self.verified.get_or_init(|| self.proof.verify(&keys, self.by_listener, challenge, &b.listener_key)))
    }
}

/// Who the two sides of a connection showed themselves to be, or are by a record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub own: Option<ActorId>,
    /// The peer's actor: of a record, one whose proof stood.
    pub peer: Option<ActorId>,
    /// Its latest proof, and the last that stood while the latest does not: a peer proving new keys ahead of the
    /// successions that give them loses nothing meanwhile.
    pub claims: Vec<Claim>,
    pub record: bool,
}

/// What that comes to here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub sides: Arc<Sides>,
    /// A proof of the peer's stands; `latest`: the last it gave does.
    pub stands: bool,
    pub latest: bool,
    /// Its latest proof is signed by none of the keys it names.
    pub forged: bool,
    /// The keys this side's actor is proved by now.
    pub signs: Option<SignedBy>,
}

/// Invariant: a listener looks at no proof of an actor that nothing names beside the one it showed. Whether it stands or is false
/// would tell that this node holds that actor's keys, so that another of its own is the node's too. (A dialer sought its peer.)
fn seen(engine: &Engine, x: &Shown) -> Seen {
    let looks = |c: &Claim| c.by_listener || x.own.is_some_and(|own| engine.names_both(&own, &c.proof.by.actor));
    let judged: Vec<Option<bool>> = x.claims.iter().map(|c| c.verifies(engine).filter(|_| looks(c))).collect();
    let by = |any: bool| x.claims.iter().zip(&judged).position(|(c, ok)| *ok == Some(true) && engine.current(&c.proof.by, Role::Read, any));
    let standing = by(false);
    let stands = x.record || standing.is_some();
    let mut sides = Sides::default();
    if let Some(own) = &x.own {
        let alone = |a: ActorId| [By::Now(a), By::May(a)].into_iter().map(|a| (a, Role::Admin)).collect::<Roles>();
        // what the public has takes no proof
        sides = Sides { own: alone(*own), peer: alone(ActorId::PUBLIC) };
        if let Some(peer) = x.peer.as_ref().filter(|_| stands || by(true).is_some()) {
            let both = engine.common(own, peer);
            sides = Sides { own: both.0.clone(), peer: both.1.clone() };
            if !stands {
                // one side of a fork of its keys: served what is kept in a blind store
                sides.peer.retain(|a, _| matches!(a, By::May(_)) || a.actor().is_public());
            }
        }
    }
    let signs = x.own.as_ref().filter(|_| !x.record).and_then(|a| engine.shows(a)).map(|s| s.by().clone());
    Seen { sides: Arc::new(sides), stands, latest: standing == Some(0), forged: judged.first() == Some(&Some(false)), signs }
}

/// How this node's own role on a thing ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnEnd {
    /// By what writes; none: it stands.
    pub writes: BTreeSet<CommitId>,
    /// A self-revoke is among them that is not out (spec/keys.md §12).
    pub owed: bool,
}

/// What may have moved since the last look; the first names everything.
#[derive(Default)]
pub struct Due {
    /// Units this node syncs, follows or wants, or did.
    pub units: BTreeSet<Unit>,
    /// Connections and records for which `Holds::seen` moved.
    pub conns: BTreeSet<ConnId>,
    pub records: BTreeSet<RecordId>,
    /// Things on which this node's own role ended, by what, or stands again.
    pub lost: Vec<(Tid, OwnEnd)>,
}

impl Due {
    pub fn is_empty(&self) -> bool {
        self.units.is_empty() && self.conns.is_empty() && self.records.is_empty() && self.lost.is_empty()
    }
}

pub trait Holds {
    fn rng(&mut self) -> &mut dyn NodeRng;
    fn due(&mut self) -> Due;
    fn naming(&mut self, s: &Unit) -> Option<Naming>;

    /// The name a dial looks for (spec/sync-opens.md §2 Exchange, 1).
    fn seeks(&mut self, conn: ConnId) -> Option<Name>;
    /// This node's actors, each with its name.
    fn names(&mut self) -> Vec<(ActorId, Name)>;
    /// The key of what this node calls itself as `own` to the peer of name `peer` (`osis_crypto::kdf::node_name`).
    fn name_key(&mut self, own: &ActorId, peer: &Name) -> [u8; 32];
    /// Whom this node shows whoever is found at `name`, for a link or locator it redeems there; `true`: a link's actor.
    fn asks_as(&mut self, name: &Name) -> BTreeSet<(ActorId, bool)>;
    /// Whom this node shows one that showed `peer`.
    fn meets_as(&mut self, peer: &ActorId) -> BTreeSet<ActorId>;
    /// A proof of this node's actor `own` over `b`.
    fn prove(&mut self, own: &ActorId, b: &Binding, by_listener: bool) -> Option<Proof>;

    /// What `x` comes to, followed from here on by `due`; none: followed no more.
    fn seen(&mut self, at: Party, x: Option<Shown>) -> Seen;
    /// The writes by which the role `side` had on `t` ended, where none stands.
    fn ended(&mut self, t: &Tid, side: &Roles) -> BTreeSet<CommitId>;
    /// The role commits of `t` that give `side` its role there.
    fn given(&mut self, t: &Tid, side: &Roles) -> BTreeSet<CommitId>;
    /// The successions that replaced keys of `by`.
    fn replaced_by(&mut self, by: &SignedBy) -> BTreeSet<CommitId>;
    /// Held role commits as another is shown them, each after those it names.
    fn shown(&mut self, seeds: &BTreeSet<CommitId>) -> Certificates;
    /// Takes role commits a peer showed: which these are.
    fn take(&mut self, shown: &Certificates) -> Result<BTreeSet<CommitId>>;
}

/// Whom a `Seen` is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Party {
    Conn(ConnId),
    Record(RecordId),
}

/// What of the node opens follows: a step settles only the keys whose reads moved.
#[derive(Clone)]
pub struct Fx {
    set: crate::set::SyncsFollow,
    wanted: Option<[Feed<Tid>; 2]>,
    wants: Effects<Tid, bool>,
    units: Effects<Unit, Option<Naming>>,
    shown: std::collections::BTreeMap<Party, Shown>,
    seen: Effects<Party, Seen>,
    lost: Effects<Tid, OwnEnd>,
}

impl Default for Fx {
    fn default() -> Fx {
        Fx {
            set: Default::default(),
            wanted: None,
            wants: Effects::new("opens: wanted"),
            units: Effects::new("opens: units"),
            shown: Default::default(),
            seen: Effects::new("opens: sides"),
            lost: Effects::new("opens: own roles ended"),
        }
    }
}

impl std::fmt::Debug for Fx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fx")
    }
}

impl Fx {
    /// A record left memory.
    pub fn unloaded(&mut self, id: RecordId) {
        self.shown.remove(&Party::Record(id));
        self.seen.unwant(&Party::Record(id));
    }
}

/// The product's `Holds`.
pub struct NodeHolds<'a, 'c> {
    pub cx: &'a mut Cx<'c>,
    pub fx: &'a mut Fx,
    pub dials: &'a Dials,
    pub redeem: &'a Redemptions,
}

fn naming(cx: &mut Cx, s: &Unit) -> Option<Naming> {
    let engine = &*cx.engine;
    let held = cx.store.holding(s).filter(|h| *h != Holding::Wanted);
    let Some(t) = s.tid() else {
        return held.map(|_| Naming { class: SourceClass::Open, to: BTreeMap::new(), names: BTreeSet::new(), behind: BTreeSet::new(), wanted_as: BTreeSet::new() });
    };
    let class = match held {
        Some(h) => class_of(h),
        None if !s.is_kept() && engine.wants(&t) => SourceClass::Wanted,
        None => return None,
    };
    let wanted_as = if class == SourceClass::Wanted || engine.served(&t).contains_key(&By::Now(ActorId::PUBLIC)) { engine.wanted_for(&t) } else { BTreeSet::new() };
    let (names, behind) = engine.keys_of(&t);
    Some(Naming { class, to: engine.served(&t), names, behind, wanted_as })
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
            if let Some(t) = s.tid() {
                fx.lost.want(t);
                // a thing let go whose strong stands is wanted from here
                fx.wants.want(t);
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
                fx.units.want(Unit::Thing(t));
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
        for at in fx.seen.due() {
            let x = fx.shown.get(&at).cloned().unwrap_or_default();
            if fx.seen.settle(&at, || seen(cx.engine, &x)).is_some() {
                match at {
                    Party::Conn(c) => drop(out.conns.insert(c)),
                    Party::Record(r) => drop(out.records.insert(r)),
                }
            }
        }
        for t in fx.lost.due() {
            let held = || [Unit::Thing(t), Unit::Kept(t)].iter().any(|s| cx.store.holding(s).is_some_and(|h| h != Holding::Wanted));
            let end = || OwnEnd { writes: cx.engine.own_role_ended(&t), owed: cx.engine.revoke_waits_under(&Unit::Thing(t)) };
            if let Some((was, now)) = fx.lost.settle(&t, || if held() { end() } else { OwnEnd::default() }) {
                if was.is_some_and(|w| !w.writes.is_empty()) || !now.writes.is_empty() {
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

    fn seeks(&mut self, conn: ConnId) -> Option<Name> {
        self.dials.seeks(conn)
    }

    fn names(&mut self) -> Vec<(ActorId, Name)> {
        self.cx.engine.names()
    }
    fn name_key(&mut self, own: &ActorId, peer: &Name) -> [u8; 32] {
        self.cx.engine.name_key(own, peer)
    }

    fn asks_as(&mut self, name: &Name) -> BTreeSet<(ActorId, bool)> {
        self.redeem.asks_as(self.cx.engine, name)
    }

    fn meets_as(&mut self, peer: &ActorId) -> BTreeSet<ActorId> {
        // a link's actor is shown where its link says alone
        self.cx.engine.meets_as(peer).into_iter().filter(|a| !self.redeem.is_link(a)).collect()
    }

    fn prove(&mut self, own: &ActorId, b: &Binding, by_listener: bool) -> Option<Proof> {
        let acting_keys = self.cx.engine.shows(own)?;
        let challenge = if by_listener { &b.dialer_challenge } else { &b.listener_challenge };
        Proof::sign(&acting_keys, by_listener, challenge, &b.listener_key, self.cx.rng).ok()
    }

    fn seen(&mut self, at: Party, x: Option<Shown>) -> Seen {
        let fx = &mut *self.fx;
        fx.seen.unwant(&at);
        let Some(x) = x else {
            fx.shown.remove(&at);
            return Seen::default();
        };
        fx.seen.want(at);
        let engine = &*self.cx.engine;
        let now = fx.seen.settle(&at, || seen(engine, &x)).map(|v| v.1).unwrap_or_default();
        fx.shown.insert(at, x);
        now
    }

    fn ended(&mut self, t: &Tid, side: &Roles) -> BTreeSet<CommitId> {
        self.cx.engine.roles_ended(t, side)
    }

    fn given(&mut self, t: &Tid, side: &Roles) -> BTreeSet<CommitId> {
        self.cx.engine.role_given_by(t, side)
    }

    fn replaced_by(&mut self, by: &SignedBy) -> BTreeSet<CommitId> {
        self.cx.engine.replaced_by(by)
    }

    fn shown(&mut self, seeds: &BTreeSet<CommitId>) -> Certificates {
        let r = self.cx.engine.shown(seeds).local();
        crate::types::OrFail::or_fail(r, self.cx.engine, self.cx.store).unwrap_or_default()
    }

    fn take(&mut self, shown: &Certificates) -> Result<BTreeSet<CommitId>> {
        self.cx.engine.take_shown(shown).local()
    }
}
