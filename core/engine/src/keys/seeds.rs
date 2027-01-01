//! The actors of things at this node (spec/actors.md §6 to §8): what `actor.0` and `seeds.0` hide, the seeds that gives,
//! who made a commit, whom the node is and as whom it can sign, and which keys of an actor are due. osis-keys has the rules
//! of seeds (`osis_keys::Behind`).
//!
//! Invariant: from a thing nothing in the clear leads to its actor, nor from an actor to its thing: both are known here by
//! what was opened under the thing's data key alone, and none of it is served or told but to who reads the thing.

use crate::engine::facts::{Fact, KeyOf, ValOf};
use crate::engine::maps::{JMap, JSetMap};
use crate::engine::rec::Rec;
use crate::engine::{State, Tx, actor_run};
use crate::error::Result;
use osis_base::{ActorId, ActingKeyId, CommitId, KeyId, Role, SuccessionId, Tid, Value};
use osis_crypto::{ActingSecret, SealSlot, Secret32, ActingSecrets, open_hidden, open_seal};
use osis_keys::{ActorView, Actors, Behind, End, SetAuthor, SetStands, SealsOf, SeedSeals, SeedWhy, Stands};
use osis_perm::{InnerAuthor, Side, Stand};
use super::read::sure;
use osis_base::memo::Cutoff;
use osis_schema::Codec;
use osis_schema::core_types::{self as ct, SeedId, Seeds};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

// ---- what was opened ----

/// What one commit on `thing` hides of its actors, opened, or what a succession of one of these tells, which counts as if on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub thing: Tid,
    /// The actors it names, each with what is to open its record's commitment to the thing.
    pub actors: ct::ActorNames,
    /// The keys of the thing it names them under.
    pub under: BTreeSet<KeyId>,
    /// Each seal of a seed, with the keys it is sealed to.
    pub seals: BTreeMap<SeedId, BTreeSet<ActingKeyId>>,
    /// The keys whose seeds it hands on as they are.
    pub earlier: BTreeSet<(ActorId, ActingKeyId)>,
    /// The role commits on `thing` a succession says made it due.
    pub causes: BTreeSet<CommitId>,
    /// Whose roles it says these took.
    pub left_out: BTreeSet<ActorId>,
    /// Per aspect of it read here, the keys not held that hide the rest of it.
    pub left: BTreeMap<String, BTreeSet<KeyId>>,
    /// The seeds it gives that this node opened and found to be none.
    pub bad: BTreeSet<SeedId>,
}

impl Part {
    fn of(thing: Tid) -> Part {
        Part { thing, actors: BTreeMap::new(), under: BTreeSet::new(), seals: BTreeMap::new(), earlier: BTreeSet::new(), causes: BTreeSet::new(), left_out: BTreeSet::new(), left: BTreeMap::new(), bad: BTreeSet::new() }
    }
}

/// What a hidden part says something of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Says {
    /// Which actors a thing has.
    Names(Tid),
    /// Whose actor one is.
    Actor(ActorId),
    /// That a thing has any.
    Any,
    /// The seeds of an actor's keys, on the thing that says so.
    Seeds(Tid, ActorId),
}

impl Rec for Part {
    fn to(&self) -> Value {
        Value::List(vec![self.thing.to(), self.actors.to_value(), self.under.to(), self.seals.to_value(), self.earlier.to(), self.causes.to(), self.left_out.to(), self.left.to_value(), self.bad.to_value()])
    }
    fn from(v: &Value) -> Option<Part> {
        let Value::List(x) = v else { return None };
        let [thing, actors, under, seals, earlier, causes, left_out, left, bad] = x.as_slice() else { return None };
        Some(Part { thing: Rec::from(thing)?, actors: Codec::from_value(actors).ok()?, under: Rec::from(under)?, seals: Codec::from_value(seals).ok()?, earlier: Rec::from(earlier)?, causes: Rec::from(causes)?, left_out: Rec::from(left_out)?, left: Codec::from_value(left).ok()?, bad: Codec::from_value(bad).ok()? })
    }
}

/// `Part`s by commit, or by succession for what it tells, and by what they say of whom.
pub struct Hidden(());

impl Fact for Hidden {
    const PREFIX: &'static [u8] = b"kh/";
    type Map = JMap<CommitId, Part>;
    type By = JSetMap<Says, CommitId>;
    fn by(c: &KeyOf<Self>, p: &ValOf<Self>) -> Vec<(Says, CommitId)> {
        let names = if p.actors.is_empty() { vec![] } else { vec![Says::Names(p.thing), Says::Any] };
        let seeds: BTreeSet<ActorId> = p.seals.keys().map(|s| s.of).chain(p.earlier.iter().map(|x| x.0)).collect();
        names.into_iter().chain(p.actors.keys().map(|f| Says::Actor(*f))).chain(seeds.into_iter().map(|f| Says::Seeds(p.thing, f))).map(|k| (k, *c)).collect()
    }
}

/// The seeds opened, by actor and key: shredded as they go. The node's own and its links' are not here.
pub struct HeldSeeds(());

impl Fact for HeldSeeds {
    const PREFIX: &'static [u8] = b"kd/";
    const SHRED: bool = true;
    type Map = JMap<(ActorId, ActingKeyId), Secret32>;
    type By = ();
    fn map() -> Self::Map {
        JMap::by_run(|k| actor_run(&k.0))
    }
}

/// Who made a commit, as this node opened it and checked the signature (spec/actors.md §6): asked once. Nobody as its
/// actor (`ActorId::NONE`): a signature that does not verify.
pub struct InnerAuthors(());

impl Rec for InnerAuthor {
    fn to(&self) -> Value {
        let signed = Value::List(self.signed.iter().map(|k| Value::bytes(&k.0)).collect());
        Value::List(vec![self.thing.to(), self.actor.to(), signed, Value::List(self.inner.iter().map(|m| m.to()).collect())])
    }
    fn from(v: &Value) -> Option<InnerAuthor> {
        let Value::List(x) = v else { return None };
        let [thing, actor, Value::List(signed), Value::List(inner)] = x.as_slice() else { return None };
        let inner = inner.first().map(|m| <InnerAuthor as Rec>::from(m).map(Box::new).ok_or(())).transpose().ok()?;
        Some(InnerAuthor { thing: Rec::from(thing)?, actor: Rec::from(actor)?, signed: signed.iter().map(|k| k.as_array().map(ActingKeyId)).collect::<Option<_>>()?, inner })
    }
}

impl Fact for InnerAuthors {
    const PREFIX: &'static [u8] = b"km/";
    type Map = JMap<CommitId, InnerAuthor>;
    type By = ();
}

/// Commit `id` is held no more. The seeds it gave stay: what they open was had.
pub(crate) fn forget_commit(ix: &mut crate::engine::Indexes, id: &CommitId) {
    ix.hidden.take(Hidden(()), id);
    ix.inner_authors.take(InnerAuthors(()), id);
}

/// What succession `s` tells is held no more: what stands of it on the thing behind its actor, and the seeds it gave, stay.
pub(crate) fn forget_succession(ix: &mut crate::engine::Indexes, s: &SuccessionId) {
    ix.hidden.take(Hidden(()), &(*s).into());
}

/// The key pairs of an actor's seeds held (`State::secrets_of`): the same where they are of the same keys.
#[derive(Clone)]
pub(crate) struct Pairs(Arc<[ActingSecret]>);

impl PartialEq for Pairs {
    fn eq(&self, o: &Pairs) -> bool {
        self.0.iter().map(ActingSecret::id).eq(o.0.iter().map(ActingSecret::id))
    }
}

impl std::fmt::Debug for Pairs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.0.iter().map(ActingSecret::id)).finish()
    }
}

// ---- whom the node is ----

impl State {
    /// The actors of `a`, as its parts that count say (spec/actors.md §7): none where this node does not read it.
    pub(crate) fn actors_of(&self, a: &Tid) -> BTreeSet<ActorId> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.actors, a, |s, a| Ok(s.read_actors_of(a))))
    }

    pub(crate) fn read_actors_of(&self, a: &Tid) -> BTreeSet<ActorId> {
        let by = self.ix.hidden.by().get(&Says::Names(*a)).into_iter().flatten();
        let named = by.filter(|c| self.part_counts(c, a, "actor.0")).filter_map(|c| self.ix.hidden.get(c)).filter(|p| p.thing == *a);
        named.flat_map(|p| osis_keys::actors_named(a, &p.actors, |f| self.actor(f)?.of())).collect()
    }

    /// The actors of `a` that no part names under a key of the floor this node writes under (spec/actors.md §7), each with what opens
    /// its record: whoever was let in without history does not know them.
    pub(crate) fn names_behind(&self, a: &Tid) -> ct::ActorNames {
        let floor = self.write_floor(a);
        if floor == 0 {
            return ct::ActorNames::new();
        }
        let parts: Vec<&Part> = self.ix.hidden.by().get(&Says::Names(*a)).into_iter().flatten().filter(|c| self.part_counts(c, a, "actor.0")).filter_map(|c| self.ix.hidden.get(c)).filter(|p| p.thing == *a).collect();
        let named = |f: &ActorId| parts.iter().any(|p| p.actors.contains_key(f) && p.under.iter().any(|k| self.key_floor(a, k) >= floor));
        self.actors_of(a).into_iter().filter(|f| !named(f)).filter_map(|f| Some((f, *parts.iter().find_map(|p| p.actors.get(&f))?))).collect()
    }

    /// The actors that `a`'s hidden parts name, whether or not their records open to it: whose key units it waits for.
    pub(crate) fn actors_claimed(&self, a: &Tid) -> impl Iterator<Item = ActorId> {
        self.ix.hidden.by().get(&Says::Names(*a)).into_iter().flatten().filter_map(|c| self.ix.hidden.get(c)).filter(|p| p.thing == *a).flat_map(|p| p.actors.keys().copied())
    }
    /// The things whose hidden parts name `f`, whether or not its record opens to them.
    pub(crate) fn claimed_by(&self, f: &ActorId) -> impl Iterator<Item = Tid> {
        self.ix.hidden.by().get(&Says::Actor(*f)).into_iter().flatten().filter_map(|c| self.ix.hidden.get(c)).map(|p| p.thing)
    }

    /// The keys of actor `f` as this node goes by them; `None`: its record is not held.
    pub(crate) fn actor_view(&self, f: &ActorId) -> Option<Arc<ActorView>> {
        self.actor(f)?;
        Some(self.keys.actor.get(f, || {
            let stand = |s| match s {
                Stand::Current => Stands::Current,
                Stand::Replaced => Stands::Replaced,
                Stand::Astray => Stands::Astray,
            };
            let sets: Vec<SetStands> = self.perm().keys(f).actors().stands(f).into_iter().map(|(_, k, s)| SetStands { keys: [k.admin, Some(k.write), Some(k.read)], stands: s.map(stand) }).collect();
            Arc::new(ActorView::of(self.keys_of(f), &sets))
        }))
    }

    pub(crate) fn actor_views(&self, of: impl IntoIterator<Item = ActorId>) -> Actors {
        of.into_iter().filter_map(|f| Some((f, self.actor_view(&f)?))).collect()
    }

    /// The seeds held of keys of `f`, current or not.
    pub(crate) fn secrets_of(&self, f: &ActorId) -> Vec<ActingSecret> {
        // (the pairs of a seed take long to make)
        self.keys.secrets.get(f, || Pairs(self.read_secrets(f).into())).0.to_vec()
    }

    /// The key pairs of held seed `k` of `f`, made once.
    fn pair_of(&self, f: &ActorId, k: &ActingKeyId) -> Option<ActingSecret> {
        self.keys.pairs.get(&(*f, *k), || Pairs(self.ix.held_seeds.get(&(*f, *k)).map(ActingSecret::from_seed).into_iter().collect())).0.first().cloned()
    }

    fn read_secrets(&self, f: &ActorId) -> Vec<ActingSecret> {
        let own = (*f == self.me()).then(|| self.id.key().clone());
        let link = self.link_actors.get(f).map(|k| (**k).clone());
        let held = self.ix.held_seeds.run(actor_run(f), (*f, ActingKeyId([0; 32]))..).take_while(|(k, _)| k.0 == *f).map(|((_, k), _)| *k).collect::<Vec<_>>();
        let held = held.into_iter().filter_map(|k| self.pair_of(f, &k));
        let public = f.is_public().then(|| osis_crypto::public_key().clone());
        own.into_iter().chain(public).chain(link).chain(held).collect()
    }

    /// Whom actors `from`, each at its level, may act as (spec/actors.md §7): themselves, the public, as everybody, and every actor of a thing on which
    /// one of these has read or above, at the lesser of the two roles; the least such set, by the grants alone. The node's
    /// own, a peer's from what it proved, and those behind a thing's actors all come of this one walk.
    pub(crate) fn behind(&self, from: impl IntoIterator<Item = (ActorId, Role)>) -> BTreeMap<ActorId, Role> {
        let mut out: BTreeMap<ActorId, Role> = BTreeMap::new();
        let more = |out: &mut BTreeMap<ActorId, Role>, f: ActorId, r: Role| out.insert(f, out.get(&f).map_or(r, |had| r.max(*had))) < Some(r);
        from.into_iter().chain([(ActorId::PUBLIC, Role::Admin)]).for_each(|(f, r)| _ = more(&mut out, f, r));
        // over the things that have an actor, few beside those an actor has a role on
        let named = self.ix.hidden.by().get(&Says::Any).into_iter().flatten().filter_map(|c| self.ix.hidden.get(c)).map(|p| p.thing);
        let things: BTreeMap<Tid, BTreeSet<ActorId>> = named.collect::<BTreeSet<Tid>>().into_iter().map(|a| (a, self.actors_of(&a))).collect();
        loop {
            let mut rose = false;
            for (a, actors) in things.iter().filter(|x| !x.1.is_empty()) {
                let role = out.iter().filter_map(|(x, l)| Some(self.grant_now(a, x)?.role.min(*l))).max().filter(|r| *r >= Role::Read);
                for f in role.iter().flat_map(|_| actors) {
                    rose |= role.is_some_and(|r| more(&mut out, *f, r));
                }
            }
            if !rose {
                return out;
            }
        }
    }

    /// Whom the node is, by the grants: from its own actor, and at read from each link it redeems (it writes as those nothing
    /// but a join). A node whose new seeds have not come yet has lost nothing by that.
    pub(crate) fn node_actors(&self) -> Arc<BTreeMap<ActorId, Role>> {
        super::read::sure(Cutoff::get_in(&mut &*self, |s| &s.keys.behind, &(), |s, ()| Ok(s.read_node_actors())))
    }

    pub(crate) fn read_node_actors(&self) -> Arc<BTreeMap<ActorId, Role>> {
        Arc::new(self.behind(self.link_actors.keys().map(|l| (*l, Role::Read)).chain([(self.me(), Role::Admin)])))
    }

    /// The highest level at which this node can sign as `f`: it holds a seed of every key current there.
    pub(crate) fn signs(&self, f: &ActorId) -> Option<Role> {
        // (a link's holds its whole key, for its join and its leave alone: `writer` picks none)
        let level = if self.link_actors.contains_key(f) { Role::Admin } else { *self.node_actors().get(f)? };
        [Role::Admin, Role::Write, Role::Read].into_iter().filter(|l| *l <= level).find(|l| self.acting_keys(f, *l).is_some())
    }

    /// What signs as `f` at `level` (spec/actors.md §4.1): its key of that level of each current set, and of those it holds of
    /// rivals it does not go by.
    pub(crate) fn acting_keys(&self, f: &ActorId, level: Role) -> Option<ActingSecrets> {
        let (view, secrets) = (self.actor_view(f)?, self.secrets_of(f));
        let held = |k: &ActingKeyId| secrets.iter().find(|s| s.id() == *k).cloned();
        let current = view.current(level).iter().map(held).collect::<Option<Vec<_>>>().filter(|c| !c.is_empty())?;
        ActingSecrets::new(*f, current.into_iter().chain(view.astray(level).iter().filter_map(held)))
    }

    /// The things behind `f` this node reads, with its actors.
    pub(crate) fn things_of(&self, f: &ActorId) -> BTreeSet<Tid> {
        let things: BTreeSet<Tid> = self.claimed_by(f).collect();
        things.into_iter().filter(|a| self.actors_of(a).contains(f)).collect()
    }

    /// The steps in from `f` to an actor of the node's with nothing behind it, by which it has `level` as `f`: per step the thing
    /// and the actor (spec/actors.md §6). Nothing where `f` has nothing behind it; `None`: it cannot act as `f`.
    pub(crate) fn steps_in(&self, f: &ActorId, level: Role) -> Option<Vec<(Tid, ActorId)>> {
        let own = self.node_actors();
        let (mut seen, mut go) = (std::iter::once(*f).collect::<BTreeSet<ActorId>>(), std::iter::once((*f, Vec::new())).collect::<std::collections::VecDeque<_>>());
        while let Some((x, way)) = go.pop_front() {
            let things = self.things_of(&x);
            if things.is_empty() {
                if x == self.me() || x.is_public() || self.link_actors.contains_key(&x) {
                    return Some(way);
                }
                continue;
            }
            for a in things {
                for g in own.keys().copied().filter(|g| self.grant_now(&a, g).is_some_and(|v| v.role >= level) && self.signs(g) >= Some(level)) {
                    if seen.insert(g) {
                        go.push_back((g, way.iter().copied().chain([(a, g)]).collect()));
                    }
                }
            }
        }
        None
    }

    // ---- keys that are due ----

    /// Every seal that counts of the seeds of `f`'s keys (spec/actors.md §7): said on a thing whose actor `f` is, by who has there the role
    /// of the level of the key; what a succession tells, by its inner author.
    ///
    /// Invariant: of an actor whose thing this node does not read it knows no seal, whoever says what elsewhere: else a stranger has
    /// others replace keys, or leave each other out of new ones.
    pub(crate) fn seals_of(&self, f: &ActorId) -> Arc<SealsOf> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.seals, f, |s, f| Ok(Arc::new(s.read_seals_of(f)))))
    }

    pub(crate) fn read_seals_of(&self, f: &ActorId) -> SealsOf {
        let mut out = SealsOf::new();
        let Some(view) = self.actor_view(f) else { return out };
        for a in self.things_of(f) {
            for (c, p) in self.parts_on_seeds(&a, f) {
                let may: BTreeSet<Role> = osis_keys::LEVELS.into_iter().filter(|l| self.speaks_of_seeds(c, &a, *l)).collect();
                for (id, to) in p.seals.iter().filter(|(id, _)| id.of == *f && view.level(&id.key).is_some_and(|l| may.contains(&l))) {
                    out.entry(id.key).or_default().insert((id.to, to.clone()));
                }
            }
        }
        out
    }

    /// What is said on `a` of the seeds of `f`'s keys, by whoever.
    fn parts_on_seeds(&self, a: &Tid, f: &ActorId) -> impl Iterator<Item = (&CommitId, &Part)> {
        self.ix.hidden.by().get(&Says::Seeds(*a, *f)).into_iter().flatten().filter_map(|c| Some((c, self.ix.hidden.get(c)?)))
    }

    /// Whether what held succession `s` tells counts, beside the seeds it opens (spec/actors.md §7 Told): who made it is in.
    ///
    /// Invariant: whoever holds replaced keys makes successions and tells in them what they like, so it is asked again at each use: what
    /// says who is in may come after. Not asked is whether this node goes by it: of two honest rivals it has to see what is wrong with
    /// the other's.
    fn heeds_told(&self, s: &SuccessionId) -> bool {
        self.ix.successions.get(s).is_some_and(|h| self.succession_in(s, h.level()))
    }

    /// Whether succession `s` that gave `key` of an actor left `to` out of its seed for a cause not held here (spec/actors.md §7 Left out).
    pub(crate) fn left_out_unheld(&self, f: &ActorId, key: &ActingKeyId, to: &ActorId) -> bool {
        let gave = self.ix.successions.by().get(&(*f, Some(*key))).into_iter().flatten();
        let told = gave.filter(|s| self.heeds_told(s)).filter_map(|s| self.ix.hidden.get(&(*s).into()));
        told.filter(|p| p.left_out.contains(to)).any(|p| p.causes.iter().any(|c| !self.ix.commits.contains_key(c)))
    }

    /// Whether what `c`, a commit on `a` or a succession of an actor of it, says of seeds there is by who has `level` on it.
    fn speaks_of_seeds(&self, c: &CommitId, a: &Tid, level: Role) -> bool {
        let s = SuccessionId(c.0);
        if let Some(h) = self.ix.successions.get(&s) {
            return self.heeds_told(&s) && h.inner_author.as_ref().is_some_and(|m| m.thing == *a && self.is_in(m, level));
        }
        let ai = || self.ix.commits.get(c)?.view.aspect(a, "seeds.0").and_then(|ai| u32::try_from(ai).ok());
        // (that it counts at all is by what its thing's grants ask of it: spec/keys.md §1)
        self.part_counts(c, a, "seeds.0") && (level == Role::Read || ai().is_some_and(|ai| { self.perm().on(a); self.perm().verdicts(c).valid_at(&osis_perm::WriteId(*c, ai), level) }))
    }

    /// `f` of actor `actor` of thing `a`, as those behind it judge its keys.
    pub(crate) fn as_behind<T>(&self, a: &Tid, actor: &ActorId, f: impl FnOnce(&Behind<'_>) -> T) -> T {
        let roles: BTreeMap<ActorId, Role> = self.grants_now(a).into_iter().map(|(x, g)| (x, g.role)).filter(|x| x.1 >= Role::Read).collect();
        // those whose keys these lead back to by the seals held
        let mut seeds = SeedSeals::new();
        let mut go: Vec<ActorId> = roles.keys().copied().chain([*actor]).collect();
        while let Some(x) = go.pop() {
            seeds.entry(x).or_insert_with(|| {
                let of = self.seals_of(&x);
                go.extend(of.values().flatten().map(|s| s.0));
                of
            });
        }
        let actors = self.actor_views(seeds.keys().copied());
        // Invariant: a succession comes apart from the seals of what it gives, and one taken for a key that leads nowhere is given a seed
        // that it takes back: two things with roles on each other would replace their keys in turn
        let lacks = |x: &ActorId, of: &SealsOf| actors.get(x).into_iter().flat_map(|v| osis_keys::LEVELS.map(|l| v.current(l).clone())).flatten().filter(|k| !of.contains_key(k)).map(|k| (*x, k)).collect::<Vec<_>>();
        let unread = seeds.iter().filter(|(x, _)| *x != actor && !self.things_of(x).is_empty()).flat_map(|(x, of)| lacks(x, of)).collect();
        f(&Behind { actor, roles: &roles, seeds: &seeds, actors: &actors, unread: &unread })
    }

    /// Whether who made commit `c` is in at `level` (spec/actors.md §6); not where that is not known.
    pub(crate) fn inner_author_in(&self, c: &CommitId, level: Role) -> bool {
        self.ix.inner_authors.get(c).is_some_and(|m| self.is_in(m, level))
    }

    /// The same of the inner author of succession `s`.
    pub(crate) fn succession_in(&self, s: &SuccessionId, level: Role) -> bool {
        self.ix.successions.get(s).and_then(|h| h.inner_author.as_ref()).is_some_and(|m| self.is_in(m, level))
    }

    fn is_in(&self, m: &InnerAuthor, level: Role) -> bool {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.inner_authors_in, &(m.clone(), level), |s, (m, l)| Ok(s.read_inner_author_in(m, *l))))
    }

    pub(crate) fn read_inner_author_in(&self, m: &InnerAuthor, level: Role) -> bool {
        // (read by the grants and keys of each step alone)
        std::iter::successors(Some(m), |m| m.inner.as_deref()).for_each(|m| _ = (self.perm().on(&m.thing), self.perm().keys(&m.actor)));
        self.perm().peek().is_in(m, level)
    }

    /// The keys of `actor`, one of `a`'s, that are due, and why (spec/actors.md §8).
    pub(crate) fn seeds_due(&self, a: &Tid, actor: &ActorId) -> BTreeMap<ActingKeyId, SeedWhy> {
        let due = sure(Cutoff::get_in(&mut &*self, |s| &s.keys.seeds_due, &(*a, *actor), |s, (a, f)| Ok(s.read_seeds_due(a, f))));
        // what is on its way may bring a seed that is not opened
        let sure_of = |w: &SeedWhy| !matches!(w, SeedWhy::Absent(_));
        if due.values().all(sure_of) || self.keys_heard(a) { due } else { due.into_iter().filter(|x| sure_of(&x.1)).collect() }
    }

    pub(crate) fn read_seeds_due(&self, a: &Tid, actor: &ActorId) -> BTreeMap<ActingKeyId, SeedWhy> {
        let held: BTreeSet<ActingKeyId> = self.secrets_of(actor).iter().map(ActingSecret::id).collect();
        let ends = self.tended(a, actor);
        // (where nobody who may be in made one of those that have it)
        let out = |k: &ActingKeyId| ends.iter().filter(|e| e.keys.contains(k)).all(End::is_out);
        let mut due = self.as_behind(a, actor, |b| b.dues(out, |k| held.contains(k), |x, to| self.opens_to(x, to)));
        due.retain(|k, _| ends.iter().any(|e| e.keys.contains(k)));
        due
    }

    /// The ends of the keys of `f`, an actor of `a`, but for those of the other side of a fork (`Behind::elsewhere`).
    pub(crate) fn tended(&self, a: &Tid, f: &ActorId) -> Vec<End> {
        let mut ends = self.ends_of_keys(f);
        if self.perm().unsettled().is_some() && ends.iter().any(|e| !e.own) {
            let may = self.roles_may(a);
            self.as_behind(a, f, |b| ends.retain(|e| !b.elsewhere(e, |x, l| may.get(x) >= Some(&l))));
        }
        ends
    }

    /// The read keys of the sets on the lines of `f`'s current ones.
    pub(crate) fn read_keys_on_line(&self, f: &ActorId) -> BTreeSet<ActingKeyId> {
        let on = self.perm().keys(f).actors().goes_by(f);
        let first = self.actor(f).map(|r| r.keys.at(Role::Read).id());
        let later = on.iter().filter_map(|s| self.ix.successions.get(s)).filter_map(|h| if let osis_perm::Gives::Keys(k) = (&h.signed.body.gives).into() { Some(k.read) } else { None });
        first.into_iter().chain(later).collect()
    }

    /// The ends of `f`'s keys, with who made them as a node behind `f` has it.
    pub(crate) fn ends_of_keys(&self, f: &ActorId) -> Vec<End> {
        let perm = self.perm().keys(f);
        let actors = perm.actors();
        let own: BTreeSet<SuccessionId> = actors.ends(f, false).into_iter().map(|e| e.0).collect();
        actors.ends(f, true).into_iter().map(|(set, k)| {
            let admin_set = actors.admin_set(f, &set).unwrap_or(set);
            let made = |s| self.ix.successions.get(s).map_or(osis_base::Ts::ZERO, |h| h.signed.body.ts);
            End { set, admin_set, keys: [k.admin.unwrap_or(k.write), k.write, k.read], own: own.contains(&set), author: self.set_author(f, &set), admin_set_author: self.set_author(f, &admin_set), made: made(&set), admin_set_made: made(&admin_set) }
        }).collect()
    }

    /// Who gave set `s` of `f`.
    /// Invariant: one that says who made it, unknown here as what it tells has not come or went, is not taken to be by one who is out
    /// (spec/actors.md §7 Told): two nodes would replace it, neither hearing of the other.
    fn set_author(&self, f: &ActorId, s: &SuccessionId) -> SetAuthor {
        if *s == SuccessionId::first(f) {
            return SetAuthor::First;
        }
        let Some(h) = self.ix.successions.get(s) else { return SetAuthor::Unknown };
        let Some(m) = &h.inner_author else { return if h.signed.body.told.is_some() { SetAuthor::Unknown } else { SetAuthor::Out { mine: false, may: false } } };
        let mine = std::iter::successors(Some(m), |m| m.inner.as_deref()).last().is_some_and(|m| m.actor == self.me());
        let level = h.level();
        let may = || self.perm().unsettled().is_some_and(|p| p.may_be_in(m, level));
        if self.is_in(m, level) { SetAuthor::In { mine } } else { SetAuthor::Out { mine, may: may() } }
    }

    /// The earlier read keys of `f` whose seeds stand on `a`.
    pub(crate) fn seeds_kept(&self, a: &Tid, f: &ActorId) -> BTreeSet<ActingKeyId> {
        self.parts_on_seeds(a, f).filter(|(c, _)| self.part_counts(c, a, "seeds.0")).flat_map(|(_, p)| &p.earlier).filter(|x| x.0 == *f).map(|x| x.1).collect()
    }

    /// Whether current keys of `f` are due, by any thing behind it this node reads. (An end it does not come to, made by who is out, stays due
    /// where this node holds no key of it: that stops nothing it writes.)
    pub(crate) fn due_behind(&self, f: &ActorId) -> bool {
        let view = self.actor_view(f);
        let current = |k: &ActingKeyId| view.iter().any(|v| osis_keys::LEVELS.iter().any(|l| v.current(*l).contains(k)));
        self.things_of(f).iter().any(|a| self.seeds_due(a, f).keys().any(current))
    }

    /// Every key for read that `f` was ever given.
    pub(crate) fn keys_for_read(&self, f: &ActorId) -> BTreeSet<ActingKeyId> {
        let first = self.actor(f).map(|r| r.keys.at(Role::Read).id());
        let later = self.successions(f).filter_map(|s| if let osis_perm::Gives::Keys(k) = (&s.1.signed.body.gives).into() { Some(k.read) } else { None });
        first.into_iter().chain(later).collect()
    }

    /// Whether a client of this node, the actor `who`, reads `t` by whom it may act as.
    pub(crate) fn client_reads(&self, who: &ActorId, t: &Tid) -> bool {
        role_as(self, &self.behind([(*who, Role::Admin)]), t, Side::Own) >= Some(Role::Read)
    }
}

/// Holds `secrets`, keys of `f` this node drew or opened.
pub(crate) fn keep_seeds<'a>(tx: &mut Tx<'_>, f: &ActorId, secrets: impl Iterator<Item = &'a ActingSecret>) {
    for s in secrets {
        tx.core.ix.held_seeds.put(HeldSeeds(()), (*f, s.id()), s.seed().clone());
    }
}

/// Every seed held of `f`'s keys goes.
pub(crate) fn drop_seeds(tx: &mut Tx<'_>, f: &ActorId) {
    let keys: Vec<(ActorId, ActingKeyId)> = tx.core.ix.held_seeds.run(actor_run(f), (*f, ActingKeyId([0; 32]))..).take_while(|(k, _)| k.0 == *f).map(|(k, _)| *k).collect();
    for k in keys {
        tx.core.ix.held_seeds.take(HeldSeeds(()), &k);
    }
}

// ---- opening ----

/// Opens what held commits on `a` hide of its actors and that is not opened yet, then every seed the seeds held open. Whether
/// anything came of it: a seed gives a read key, which may open more.
/// Invariant: a part's bytes are read again only for what may open now and did not, so what a call costs follows what came.
pub(crate) fn open(tx: &mut Tx<'_>, a: &Tid) -> Result<bool> {
    let mut any = false;
    for ak in [ct::ACTOR.name(), ct::SEEDS.name()] {
        let on: Vec<CommitId> = tx.core.ix.by_aspect.get(&(*a, ak.clone())).into_iter().flatten().map(|x| x.1).collect();
        for c in on {
            if !tx.core.st.may_give(&c, a, ak.as_str()) {
                continue;
            }
            let Some(ai) = tx.core.ix.commits.get(&c).and_then(|m| m.view.aspect(a, ak.as_str()).filter(|ai| m.holds(*ai))) else { continue };
            let Some(d) = crate::apply::held_part(tx, &c, ai)? else { continue };
            let hidden = d.fragment().read().and_then(|v| ct::Hidden::from_value(&v).ok()).unwrap_or_default();
            let mut left = BTreeSet::new();
            for (id, sealed) in hidden {
                let Some(k) = tx.core.data_key(a, &id) else {
                    left.insert(id);
                    continue;
                };
                let Some(v) = open_hidden(a, ak.as_str(), &id, k.secret(), &sealed).ok().and_then(|pt| Value::from_bytes(pt.as_slice())) else { continue };
                if ak == ct::SEEDS.name() {
                    if let Ok(s) = Seeds::from_value(&v) {
                        any |= take_seeds(tx, &c, a, &s);
                    }
                } else if let Ok(actors) = ct::ActorNames::from_value(&v) {
                    any |= file(tx, &c, a, |p| {
                        p.actors.extend(actors);
                        p.under.insert(id);
                    });
                }
            }
            // (what was read stays read once its key goes)
            file(tx, &c, a, |p| {
                let had = p.left.remove(ak.as_str());
                p.left.insert(ak.as_str().to_string(), left.into_iter().filter(|k| had.as_ref().is_none_or(|h| h.contains(k))).collect());
            });
        }
    }
    Ok(any)
}

impl State {
    /// Whether what aspect `ak` of held commit `c` hides on `a` may give something now: it was not read yet, a key for more of it came, or
    /// one of its seeds that this node lacks may open.
    fn may_give(&self, c: &CommitId, a: &Tid, ak: &str) -> bool {
        let Some(p) = self.ix.hidden.get(c) else { return true };
        let Some(left) = p.left.get(ak) else { return true };
        let lacks = |of: &ActorId, k: &ActingKeyId| self.ix.held_seeds.get(&(*of, *k)).is_none() && self.key_of(of, k).is_some();
        left.iter().any(|k| self.data_key(a, k).is_some())
            || ak == ct::SEEDS.name().as_str() && (p.earlier.iter().any(|(f, k)| lacks(f, k) && !p.bad.contains(&handed(f, k)))
                || p.seals.iter().any(|(id, to)| !p.bad.contains(id) && lacks(&id.of, &id.key) && self.opens_to(&id.to, to)))
    }

    /// Whether this node holds a seed of each of `keys`, `actor`'s.
    fn opens_to(&self, actor: &ActorId, keys: &BTreeSet<ActingKeyId>) -> bool {
        let mine = self.secrets_of(actor);
        keys.iter().all(|k| mine.iter().any(|m| m.id() == *k))
    }
}

/// Seed `k` of `f` handed on as it is, among what a part gives (`Part::bad`).
fn handed(f: &ActorId, k: &ActingKeyId) -> SeedId {
    SeedId { of: *f, key: *k, to: ActorId::NONE }
}

fn file(tx: &mut Tx<'_>, c: &CommitId, a: &Tid, f: impl FnOnce(&mut Part)) -> bool {
    let mut p = tx.core.ix.hidden.get(c).cloned().unwrap_or_else(|| Part::of(*a));
    f(&mut p);
    tx.core.ix.hidden.put(Hidden(()), *c, p)
}

/// Takes seeds `s` that commit `c` gives on `a`: files whom each is sealed to, and holds those this node opens. Whether that
/// is anything new.
/// Invariant: a seed is held only where its key pairs are a key that the actor's own unit names, so a false one does nothing
/// (spec/actors.md §7).
pub(crate) fn take_seeds(tx: &mut Tx<'_>, c: &CommitId, a: &Tid, s: &Seeds) -> bool {
    let mut any = file(tx, c, a, |p| {
        p.seals.extend(s.seals.iter().map(|(id, x)| (*id, x.keys.clone())));
        p.earlier.extend(s.earlier.keys().map(|n| (n.of, n.key)));
    });
    let lacks = |tx: &Tx<'_>, id: &SeedId| tx.core.ix.held_seeds.get(&(id.of, id.key)).is_none() && tx.core.key_of(&id.of, &id.key).is_some();
    let mut bad = BTreeSet::new();
    let mut hold = |tx: &mut Tx<'_>, id: SeedId, seed: Option<Secret32>| match seed.filter(|s| ActingSecret::from_seed(s).id() == id.key) {
        Some(seed) => tx.core.ix.held_seeds.put(HeldSeeds(()), (id.of, id.key), seed),
        None => {
            bad.insert(id);
            false
        }
    };
    for (n, b) in &s.earlier {
        let id = handed(&n.of, &n.key);
        if lacks(tx, &id) {
            any |= hold(tx, id, Some(Secret32::from_bytes(*b)));
        }
    }
    for (id, x) in &s.seals {
        if !lacks(tx, id) || !tx.core.opens_to(&id.to, &x.keys) {
            continue;
        }
        let mine = tx.core.secrets_of(&id.to);
        let with: Vec<_> = x.keys.iter().filter_map(|k| mine.iter().find(|m| m.id() == *k).map(ActingSecret::kem)).collect();
        let to: Vec<ActingKeyId> = x.keys.iter().copied().collect();
        let slot = SealSlot { of: id.of.as_bytes(), key: &id.key.0, actor: &id.to, to: &to };
        any |= hold(tx, *id, open_seal(&slot, &with, &x.sealed).ok());
    }
    if !bad.is_empty() {
        file(tx, c, a, |p| p.bad.extend(bad));
    }
    any
}

/// Opens what each held succession of `f` tells and was not opened yet (spec/actors.md §7 Told): who made it, which is kept, its seeds,
/// which count as if on the thing behind `f`, and its causes, received as if they came there. Whether anything came of it.
pub(crate) fn open_told_of(tx: &mut Tx<'_>, f: &ActorId) -> Result<bool> {
    if tx.core.things_of(f).is_empty() {
        return Ok(false);
    }
    let new: Vec<SuccessionId> = tx.core.successions(f).map(|s| s.0).filter(|s| tx.core.ix.tolds.contains_key(s) && tx.core.ix.hidden.get(&(*s).into()).is_none() && !tx.core.duties.told_aside.contains(s)).collect();
    let mut any = false;
    for s in new {
        let Some(sealed) = crate::actors::told(tx, &s)? else { continue };
        let st = &tx.core.st;
        let Some(signed) = st.ix.successions.get(&s).map(|h| h.signed.clone()) else { continue };
        let open = st.things_of(f).into_iter().find_map(|a| st.data_keys_of(&a).into_iter().find_map(|(_, k)| signed.open_told(&sealed, &k).ok().flatten()).map(|t| (a, t)));
        let Some((a, t)) = open else { continue };
        let made = made_by(st, &t.digest, (a, t.inner_author));
        let c: CommitId = s.into();
        let commits: Vec<osis_commit::CommitBlob> = t.told.commits.iter().filter_map(|b| osis_commit::CommitBlob::decode(b).ok()).collect();
        let causes: BTreeSet<CommitId> = commits.iter().map(osis_commit::CommitBlob::id).chain(t.told.lacking.iter().copied()).collect();
        // whole or not at all
        let r = tx.step(crate::engine::Step::Told, |tx| {
            crate::actors::set_inner_author(tx, &s, made);
            file(tx, &c, &a, |p| (p.causes, p.left_out) = (causes, t.told.left_out.clone()));
            take_seeds(tx, &c, &a, &t.told.seeds);
            commits.into_iter().filter(|b| b.header.role.is_some() && b.header.aspects.iter().all(|x| x.tid == a)).try_for_each(|b| crate::apply::take_told(tx, b))
        });
        match r {
            Err(e) if e.is_store() => return Err(e),
            Err(_) => drop(tx.core.duties.told_aside.insert(s)),
            Ok(()) => any = true,
        }
    }
    Ok(any)
}

/// Opens who made each held commit by `f` that says so and was not opened yet.
pub(crate) fn open_inner_authors(tx: &mut Tx<'_>, f: &ActorId) -> Result<bool> {
    let new: Vec<CommitId> = tx.core.ix.unmade.get(f).into_iter().flatten().copied().collect();
    let mut any = false;
    for c in new {
        any |= open_inner_author(tx, &c)?;
    }
    Ok(any)
}

/// Opens who made held commit `c`, where this node is behind its author.
pub(crate) fn open_inner_author(tx: &mut Tx<'_>, c: &CommitId) -> Result<bool> {
    let c = *c;
    let says = tx.core.ix.commits.get(&c).is_some_and(|m| m.header.inner_author.is_some() && !tx.core.things_of(&m.view.by.actor).is_empty());
    let mut any = false;
    if says {
        let Some(b) = tx.get_commit(&c)? else { return Ok(false) };
        let Some(h) = tx.core.ix.commits.get(&c).map(|m| m.header.clone()) else { return Ok(false) };
        if let Some(m) = inner_author(&tx.core.st, &h, &b.sigs) {
            any |= tx.core.ix.inner_authors.put(InnerAuthors(()), c, m);
            crate::engine::filing::made(tx.core, &c);
            tx.core.ix.held.touch_commit(c);
            tx.core.update_perm();
        }
    }
    Ok(any)
}

/// Opens who made held commit `c` (spec/actors.md §6), a step in at a time as far as this node reads, once: `None` where this
/// node is not behind its author, or its key has not come.
pub(crate) fn inner_author(st: &State, h: &osis_commit::Header, sigs: &osis_commit::Sigs) -> Option<InnerAuthor> {
    let of = h.inner_digest()?;
    Some(made_by(st, &of, step_in(st, &of, &h.by.actor, sigs.inner_author.as_deref()?)?))
}

/// The next step in from `f`, `sealed` of what is made of digest `of`, and the thing behind `f` it is on.
fn step_in(st: &State, of: &[u8; 32], f: &ActorId, sealed: &[u8]) -> Option<(Tid, osis_commit::InnerAuthor)> {
    st.things_of(f).into_iter().find_map(|a| st.data_keys_of(&a).into_iter().find_map(|(_, k)| osis_commit::InnerAuthor::open(of, sealed, &k).ok()?).map(|m| (a, m)))
}

/// Step `m`, on thing `a`, and those further in, each checked.
fn made_by(st: &State, of: &[u8; 32], (a, m): (Tid, osis_commit::InnerAuthor)) -> InnerAuthor {
    let keys: Option<Vec<_>> = m.by.keys().iter().map(|k| st.key_of(&m.by.actor, k).cloned()).collect();
    let held = keys.is_some_and(|k| m.verify(of, &k).is_ok());
    let inner = m.inner.as_ref().and_then(|i| step_in(st, of, &m.by.actor, i)).map(|x| Box::new(made_by(st, of, x)));
    InnerAuthor { thing: a, actor: if held { m.by.actor } else { ActorId::NONE }, signed: m.by.keys().to_vec(), inner }
}

/// The role `side` may read `who` to have on `t`, whom it may act as included.
pub(crate) fn role_as(st: &State, who: &BTreeMap<ActorId, Role>, t: &Tid, side: Side) -> Option<Role> {
    let grants = st.perm().grants(t, side);
    let of = who.iter().filter_map(|(a, l)| Some(grants.get(a)?.role.min(*l)));
    of.max()
}
