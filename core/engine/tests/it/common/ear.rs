//! The ear: what each party of a world could open, found by trying every secret it ever came by on every
//! ciphertext the world ever made, and judged by a log of who held which role when. Nothing here asks a node
//! what it holds, nor looks a secret up by a name somebody wrote.
//!
//! Every party is taken to have every ciphertext: what a blind store or a network gives up is nobody's
//! protection. So what a party opens turns on its secrets alone: its seeds, and what its node ever opened.
//!
//! - **Opening** (`Ears`): the secrets of all parties are tried on all ciphertexts once. Each that opens is a
//!   `Step`: what it takes, what it gives. A party's reach is what the steps give from its own secrets.
//! - **The log** (`Log`): the role commits made, read in the clear, replayed by a few lines of their own.
//! - **Judged**: a party opens a content part, or holds a key by which it could, only where the log has it
//!   reading the thing at some time since the part or key was made, and, where its grant gave no history, from
//!   before it. Who made a key, or wrote, and by what right, is no matter.
//! - **Served** (`Ears::served`): a party is taken to hold a role on a thing only while the log, as far as whoever
//!   takes it so had heard it, gives it that role in one whole reading.
//! - **Excused** (`Log::excused`): the windows of issues/removed-party-reads-until-actors-rotate.md, and no
//!   others, each computed from the log and from who was linked to whom at each quiet.

// osis-sync's World has one too, and each world asks what it needs
#![allow(dead_code)]

use osis_base::{Actor, CommitId, CreationRecord, KeyActorId, KeyId, Role, Tid, Ts, Value};
use osis_blob::Wrap;
use osis_commit::{CommitBlob, Envelope, Header, Kind};
use osis_crypto::{BoxSlot, KemSecret, KeyActor, ReadKey, Secret32, Trial};
use osis_schema::core_types as ct;
use osis_schema::{Codec, RawKey};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

type Opener = (Trial, What);

/// What a secret may be, which decides what is derived of it.
#[allow(clippy::large_enum_variant)]
enum What {
    /// A read key, or one a box, an entry or a node had as one.
    Read(ReadKey),
    /// The read key of a thing derived at its mint admin's.
    Derived(ReadKey),
    /// A key actor.
    Actor(KeyActor),
    /// A blob key or a roles secret.
    Other,
}

impl What {
    fn kem(&self) -> Option<&KemSecret> {
        match self {
            What::Read(k) | What::Derived(k) => Some(k.kem()),
            What::Actor(a) => Some(a.kem()),
            What::Other => None,
        }
    }
}

/// A ciphertext nothing opened yet.
#[derive(Clone)]
enum Shut {
    /// A blob's key, and the blob.
    Wrap(osis_base::BlobId, Vec<u8>, Arc<Vec<u8>>),
    /// A section of a commit, in a blob whose key is the secret named.
    Section(usize, Arc<Header>, osis_commit::Section),
    /// The layers of a box still shut: its bytes, what opened the outer ones, the key it is of.
    Box(Arc<(Tid, KeyId, Actor, BTreeSet<KeyId>)>, Value, Vec<usize>),
    History(Tid, KeyId, ct::HistoryBox),
}

/// Who has all of `needs` has all of `gives`, and reads `items`.
#[derive(Clone)]
struct Step {
    needs: Vec<usize>,
    gives: Vec<usize>,
    items: Vec<Item>,
}

/// What is judged: a content part, or a key of a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Item {
    Part(CommitId, usize),
    /// As the key of this thing: an ID is its writer's word.
    Key(Tid, KeyId),
}

/// What an item is, as the log has it.
#[derive(Clone)]
struct Origin {
    on: Tid,
    ts: Ts,
    by: Tid,
    /// The quiets before it was made.
    after: usize,
}

#[derive(Clone, Default)]
struct Party {
    actors: BTreeSet<Actor>,
    node: Option<Tid>,
    has: BTreeSet<usize>,
    /// The steps not its own yet, of the first `met`.
    left: Vec<usize>,
    met: usize,
    opens: BTreeSet<Item>,
    judged: BTreeSet<Item>,
}

#[derive(Clone, Default)]
pub struct Ears {
    secrets: Vec<Arc<Opener>>,
    known: HashMap<[u8; 32], usize>,
    /// Public keys of the KEM secrets known.
    publics: HashMap<Vec<u8>, usize>,
    /// Each shut thing with how many secrets were tried on it.
    shut: Vec<(Shut, usize)>,
    seen: HashSet<[u8; 32]>,
    steps: Vec<Step>,
    parties: Vec<Party>,
    origins: BTreeMap<Item, Origin>,
    /// Every key recorded: its thing, its ID, its check; and by ID its public key.
    records: Vec<(Tid, KeyId, [u8; 32])>,
    /// Every grant's secret, by its thing and actor; and the boxes none of them names yet.
    grants: BTreeSet<(Tid, Actor, [u8; 32])>,
    unnamed: Vec<(Tid, ct::BoxKey, BTreeSet<KeyId>, Value)>,
    kems: BTreeMap<KeyId, Vec<u8>>,
    /// Per secret, how many of the log's derived things and of the records it was taken to.
    taken_to: Vec<(usize, usize)>,
    /// The parts read of each commit made.
    parts: BTreeSet<(CommitId, usize)>,
    /// Two parties of one hand.
    hand: Option<(usize, usize)>,
    pub log: Log,
}

impl Ears {
    /// One party for each node, by its node thing and key actor, and one outsider that is nobody.
    pub fn new<'a>(nodes: impl IntoIterator<Item = (Tid, &'a KeyActor)>) -> Ears {
        let mut e = Ears { parties: vec![Party { actors: [Actor::PUBLIC].into(), ..Party::default() }], ..Ears::default() };
        e.log.parties = vec![[Actor::PUBLIC].into()];
        nodes.into_iter().for_each(|(t, a)| e.joins(t, a));
        e
    }

    /// One more node: the party after those there, before the outsider.
    pub fn joins(&mut self, t: Tid, a: &KeyActor) {
        let n = self.nodes();
        self.parties.insert(n, Party { node: Some(t), actors: [Actor::PUBLIC, Actor::Thing(t)].into(), ..Party::default() });
        self.acts_as(n, a);
    }

    /// How many of its parties are nodes.
    pub fn nodes(&self) -> usize {
        self.parties.len() - 1
    }

    /// The node thing of party `p`, a node.
    pub fn node(&self, p: usize) -> Tid {
        self.parties[p].node.expect("a node")
    }

    /// Whether party `p` is the node whose node thing is `t`.
    pub fn is(&self, p: usize, t: &Tid) -> bool {
        self.parties[p].node == Some(*t)
    }

    /// Parties `a` and `b` are of one hand: what one has the other has.
    pub fn one_hand(&mut self, a: usize, b: usize) {
        self.hand = Some((a, b));
        let all: BTreeSet<Actor> = self.parties[a].actors.union(&self.parties[b].actors).copied().collect();
        [a, b].iter().for_each(|p| self.parties[*p].actors = all.clone());
        self.log.parties = self.parties.iter().map(|p| p.actors.clone()).collect();
    }

    /// Party `p` has the seed of `a`, and has it for good.
    pub fn acts_as(&mut self, p: usize, a: &KeyActor) {
        self.parties[p].actors.insert(Actor::Key(a.id()));
        self.log.parties = self.parties.iter().map(|p| p.actors.clone()).collect();
        let id = self.secret(osis_base::hash::hash(&a.keys().sign), What::Actor(a.clone()));
        self.parties[p].has.insert(id);
    }

    /// Party `p`'s node holds `keys` and `roles` secrets.
    pub fn holds(&mut self, p: usize, keys: &[ReadKey], roles: &[Secret32]) {
        for (s, what) in keys.iter().map(|k| (*k.secret().expose(), What::Read(k.clone()))).chain(roles.iter().map(|s| (*s.expose(), What::Other))) {
            let id = self.secret(s, what);
            self.parties[p].has.insert(id);
        }
    }

    fn secret(&mut self, s: [u8; 32], what: What) -> usize {
        if let Some(i) = self.known.get(&s) {
            let (i, old) = (*i, &self.secrets[*i].1);
            // a key known first as bytes, or derived, may be one more things are derived of
            if matches!((old, &what), (What::Other, What::Read(_) | What::Derived(_))) {
                self.secrets[i] = Arc::new((Trial::new(&s), what));
                self.read_key(i);
            }
            return i;
        }
        let i = self.secrets.len();
        self.known.insert(s, i);
        self.secrets.push(Arc::new((Trial::new(&s), what)));
        self.taken_to.push((0, 0));
        self.read_key(i);
        i
    }

    /// What a read key gives by itself: its roles secret, and its KEM key is known by its public one.
    fn read_key(&mut self, i: usize) {
        let o = self.secrets[i].clone();
        if let What::Read(k) | What::Derived(k) = &o.1 {
            let roles = self.secret(*k.roles_secret().expose(), What::Other);
            self.steps.push(Step { needs: vec![i], gives: vec![roles], items: vec![] });
        }
        if let Some(kem) = o.1.kem() {
            self.publics.insert(kem.public().as_bytes().to_vec(), i);
        }
    }

    /// An entry somebody sealed: a blob and its wrap.
    pub fn hears(&mut self, wrap: &Wrap, bytes: &[u8]) {
        let id = osis_blob::blob_id(bytes);
        if !self.seen.insert(osis_base::hash::hash(&[&id.0[..], wrap.as_bytes()].concat())) {
            return;
        }
        match wrap {
            Wrap::Open(w) => {
                if let Ok((k, _)) = osis_crypto::read_open_wrap(w) {
                    self.blob(None, &k, bytes);
                }
            }
            Wrap::Sealed(w) => self.shut.push((Shut::Wrap(id, w.to_vec(), Arc::new(bytes.to_vec())), 0)),
        }
    }

    /// A stamp `by` on an entry of a unit of `t` was given: `t` reaches the things of its path, as by a commit
    /// written along it (spec/sync-judgement.md §2 Evidence, Reach).
    pub fn stamped(&mut self, t: Tid, by: &osis_blob::Along) {
        self.log.written.entry(t).or_default().extend(by.path.to(&t).iter().copied().chain([by.author]));
    }

    /// A commit as its writer made it, or what is held of it: what it says in the clear goes to the log, and
    /// what it has for the holders of secrets to the rest.
    pub fn made(&mut self, b: &CommitBlob) {
        let (h, id) = (&b.header, b.id());
        // its lists go by link, which are not here: it says nothing yet
        if b.parts.iter().any(|p| p.ai >= h.aspects.len()) {
            return;
        }
        let after = self.log.quiets.len();
        let new: Vec<usize> = b.parts.iter().map(|p| p.ai).filter(|ai| self.parts.insert((id, *ai))).collect();
        for ai in new.iter().filter(|ai| h.aspects[**ai].ak.as_str() == "created.0") {
            if let Some(r) = read(b, *ai).and_then(|v| ct::CREATED.decode(&v).ok()) {
                // one filed under another thing is its writer's word
                if r.tid() == h.aspects[*ai].tid {
                    self.log.minted(r.tid(), &r);
                    self.grants.insert((r.tid(), r.actor(), osis_keys::record_secret(r.nonce())));
                }
            }
        }
        if h.kind != Kind::Role {
            if let osis_commit::Paths::One(p) = &h.path {
                h.things().into_iter().for_each(|t| self.log.written.entry(t).or_default().extend(p.to(&t).iter().copied().chain([h.author])));
            }
            for (ai, a) in h.aspects.iter().enumerate().filter(|(_, a)| !ct::is_role_class(a.ak.as_str()) && !matches!(a.ak.as_str(), "created.0" | "addenda.0" | "purge.0")) {
                let o = Origin { on: a.tid, ts: h.ts, by: h.author, after };
                self.origins.entry(Item::Part(id, ai)).or_insert_with(|| {
                    self.log.wrote.push(o.clone());
                    o
                });
            }
            return;
        }
        let Some(on) = h.aspects.first().map(|a| a.tid) else { return };
        self.log.acts.entry(id).or_insert_with(|| Act::of(h, on, after));
        let part = |ak: &str| new.iter().find(|ai| h.aspects[**ai].ak.as_str() == ak).and_then(|ai| read(b, *ai));
        let act = self.log.acts.get_mut(&id).expect("put above");
        if let Some(Value::Map(m)) = part("roles.0") {
            act.gives.extend(m.iter().filter_map(|(a, g)| Some((Actor::from_value(a).ok()?, ct::Grant::from_value(g).ok()?))));
            self.grants.extend(act.gives.iter().filter_map(|(a, g)| Some((on, *a, g.secret?))));
        }
        let keys = part("keys.0").and_then(|v| ct::KEYS.decode(&v).ok());
        for (k, r) in keys.iter().flat_map(|k| &k.records) {
            let ct::KemKey::X25519MlKem768(kem) = &r.kem;
            self.kems.insert(*k, kem.clone());
            self.records.push((on, *k, r.check));
            // a derived key was there before its record
            if r.base.is_none() {
                act.rotates = true;
                self.origins.insert(Item::Key(on, *k), Origin { on, ts: h.ts, by: h.author, after });
            }
        }
        let Some(secrets) = part("secrets.0").and_then(|v| ct::SECRETS.decode(&v).ok()) else { return };
        // what a box is sealed to is in the part beside
        let keys = keys.or_else(|| h.aspects.iter().position(|a| a.ak.as_str() == "keys.0").and_then(|ai| read(b, ai)).and_then(|v| ct::KEYS.decode(&v).ok())).unwrap_or_default();
        self.unnamed.extend(secrets.boxes.into_iter().map(|(b, v)| (on, b, keys.sealed_to.get(&b).cloned().unwrap_or_default(), v)));
        self.name_boxes();
        self.shut.extend(secrets.history.into_iter().map(|(k, h)| (Shut::History(on, k, h), 0)));
    }

    /// Reads whom each box not read yet is for, by the secrets of the grants made so far.
    fn name_boxes(&mut self) {
        for (on, b, to, v) in std::mem::take(&mut self.unnamed) {
            let keys = ct::Keys { sealed_to: [(b, to.clone())].into(), ..ct::Keys::default() };
            let known = |m: &Tid| Arc::new(self.records.iter().filter(|r| r.0 == *m).map(|r| r.1).collect());
            let names = osis_keys::Names::read(&keys, &[b].into(), self.grants.iter().filter(|x| x.0 == on).map(|x| (x.1, x.2)), known);
            let Some((actor, to)) = names.get(&b).cloned() else {
                self.unnamed.push((on, b, to, v));
                continue;
            };
            self.log.boxed.extend(actor.thing().map(|a| (on, a)));
            if let (Actor::PUBLIC, Ok(s)) = (actor, osis_crypto::open_public_box(&v)) {
                let s = self.secret(*s.expose(), What::Read(ReadKey::new(s.clone())));
                self.steps.push(Step { needs: vec![], gives: vec![s], items: vec![] });
                continue;
            }
            self.shut.push((Shut::Box(Arc::new((on, b.key, actor, to)), v, vec![]), 0));
        }
    }

    /// A blob under its key `k`, which whoever has secret `by` has, or everyone.
    fn blob(&mut self, by: Option<usize>, k: &Secret32, bytes: &[u8]) {
        let key = self.secret(*k.expose(), What::Other);
        self.steps.push(Step { needs: by.into_iter().collect(), gives: vec![key], items: vec![] });
        let Ok((_, plain)) = osis_blob::open(bytes, k) else { return };
        // a record blob, or a piece of a value, which nothing but a part names
        let Ok(env) = Envelope::decode(&plain) else { return };
        let h = Arc::new(env.header);
        self.shut.extend(env.sections.into_iter().map(|s| (Shut::Section(key, h.clone(), s), 0)));
    }

    /// Opens all that the secrets known open, each tried once on each ciphertext.
    fn try_all(&mut self) {
        self.name_boxes();
        loop {
            let (known, left) = (self.secrets.len(), std::mem::take(&mut self.shut));
            let before = left.len();
            for (s, tried) in left {
                if tried == known || !self.opens(&s, tried, known) {
                    self.shut.push((s, known));
                }
            }
            // what each read key is the base of, and which recorded key it is
            for i in 0..known {
                let o = self.secrets[i].clone();
                let (What::Read(k) | What::Derived(k)) = &o.1 else { continue };
                let (to, matched) = std::mem::replace(&mut self.taken_to[i], (self.log.derived.len(), self.records.len()));
                let derives = matches!(o.1, What::Read(_));
                #[allow(clippy::unnecessary_to_owned)] // what it gives adds to the rest
                for t in self.log.derived[to..].to_vec().into_iter().filter(|_| derives) {
                    let d = k.derive(&t);
                    let d = self.secret(*d.secret().expose(), What::Derived(d.clone()));
                    self.steps.push(Step { needs: vec![i], gives: vec![d], items: vec![] });
                }
                let items: Vec<Item> = self.records[matched..].iter().filter(|(t, _, check)| k.check(t) == *check).map(|x| Item::Key(x.0, x.1)).filter(|x| self.origins.contains_key(x)).collect();
                if !items.is_empty() {
                    self.steps.push(Step { needs: vec![i], gives: vec![], items });
                }
            }
            if self.secrets.len() == known && self.shut.len() == before {
                return;
            }
        }
    }

    /// Whether one of the secrets from the `tried`th on opens `s`.
    fn opens(&mut self, s: &Shut, tried: usize, known: usize) -> bool {
        match s {
            Shut::Wrap(id, w, bytes) => {
                let w = std::slice::from_ref(w);
                let Some((i, k)) = (tried..known).find_map(|i| Some((i, self.secrets[i].0.unwraps(id, w).pop()?))) else { return false };
                self.blob(Some(i), &k, bytes);
            }
            Shut::Section(blob, h, s) => {
                let id = h.id();
                let opens = |i: &usize| s.open(&id, h.is_split(), self.secrets[*i].0.key()).ok().flatten();
                let hint = (tried == 0).then_some(*blob);
                let Some((i, c)) = hint.into_iter().chain(tried..known).find_map(|i| Some((i, opens(&i)?.0))) else { return false };
                let items = c.parts.iter().map(|p| Item::Part(id, p.ai)).filter(|x| self.origins.contains_key(x)).collect();
                self.steps.push(Step { needs: vec![*blob, i], gives: vec![], items });
            }
            Shut::Box(slot, v, outer) => {
                let (thing, key, actor, to) = &**slot;
                let to: Vec<KeyId> = to.iter().copied().collect();
                let ad = BoxSlot { thing, key, actor, to: &to }.ad();
                let Some(Value::Bytes(bytes)) = osis_crypto::sealed_bytes(v).ok().map(Value::Bytes) else { return true };
                // the keys it says it is sealed to first: a try is slow, and they are right but where somebody lied
                let said = to.iter().filter_map(|k| self.publics.get(self.kems.get(k)?)).copied();
                let Some((i, payload)) = said.collect::<Vec<_>>().into_iter().chain(tried..known).find_map(|i| Some((i, osis_crypto::open_sealed(self.secrets[i].1.kem()?, &ad, &bytes).ok()?))) else { return false };
                let mut needs = outer.clone();
                needs.push(i);
                match <[u8; 32]>::try_from(&payload[..]) {
                    Ok(s) => {
                        let s = self.secret(s, What::Read(ReadKey::new(Secret32::from_bytes(s))));
                        self.steps.push(Step { needs, gives: vec![s], items: vec![] });
                    }
                    Err(_) => self.shut.extend(osis_base::decode(&payload, &osis_base::Limits::DEFAULT).ok().map(|v| (Shut::Box(slot.clone(), v, needs), 0))),
                }
            }
            Shut::History(t, at, h) => {
                let n = h.boxed.len().saturating_sub(osis_crypto::aead::TAG_LEN) / 64;
                let Some((i, found)) = (tried..known).find_map(|i| Some((i, osis_crypto::open_history(t, at, self.secrets[i].0.key(), &h.nonce, n, &h.boxed).ok()?))) else { return false };
                let gives = found.into_iter().map(|(_, s)| self.secret(*s.expose(), What::Read(ReadKey::new(s.clone())))).collect();
                self.steps.push(Step { needs: vec![i], gives, items: vec![] });
            }
        }
        true
    }

    /// Finds what each party opens by now, and says what of it, or of what it holds, the log gives it no right to.
    pub fn listen(&mut self) -> Vec<String> {
        self.try_all();
        if let Some((a, b)) = self.hand {
            let all: BTreeSet<usize> = self.parties[a].has.union(&self.parties[b].has).copied().collect();
            [a, b].iter().for_each(|p| self.parties[*p].has = all.clone());
        }
        for p in &mut self.parties {
            p.left.extend(p.met..self.steps.len());
            p.met = self.steps.len();
            loop {
                let before = p.left.len();
                p.left.retain(|s| {
                    let s = &self.steps[*s];
                    let mine = s.needs.iter().all(|x| p.has.contains(x));
                    if mine {
                        p.has.extend(&s.gives);
                        p.opens.extend(&s.items);
                    }
                    !mine
                });
                if p.left.len() == before {
                    break;
                }
            }
        }
        let mut out = Vec::new();
        for (n, p) in self.parties.iter_mut().enumerate() {
            for x in p.opens.difference(&p.judged.clone()) {
                let o = &self.origins[x];
                p.judged.insert(*x);
                if p.node != Some(o.by) && let Some(why) = self.log.wrong(&p.actors, o) {
                    out.push(format!("{} opens {x:?} of {:?}, made by {:?} at {:?}: {why}", if p.node.is_some() { format!("party {n}") } else { "an outsider".into() }, o.on, o.by, o.ts));
                }
            }
        }
        out
    }

    /// All is at rest at `now`, node `i` linked to node `j` for each of `links`.
    pub fn rests(&mut self, links: &BTreeSet<(usize, usize)>, now: Ts) {
        self.log.rests(links, now);
    }

    /// Party `from` serves party `to` by role `need` on `t` at `now`: what is wrong with that.
    pub fn served(&self, from: usize, to: usize, t: &Tid, need: Role, now: Ts) -> Option<String> {
        let (who, by) = (&self.parties[to].actors, self.parties[from].node?);
        let at = Origin { on: *t, ts: now, by, after: self.log.quiets.len() };
        let crossed: BTreeSet<Tid> = self.log.crossed().into_iter().flat_map(|(a, b)| [self.log.acts[&a].by, self.log.acts[&b].by]).collect();
        // one who made a fork reads by its own side alone, or the one it took since
        let own = self.log.sides.get(&by).copied().or(crossed.contains(&by).then_some(by));
        let sides = [None].into_iter().chain(crossed.iter().copied().map(Some)).filter(|s| own.is_none() || *s == own);
        for side in sides.collect::<BTreeSet<_>>() {
            let role = self.log.replay(side, now, |_, _| ()).role(who, t, now);
            if role.is_some_and(|x| x.role >= need) || self.log.unheard(side, who, &at, need) {
                return None;
            }
        }
        Some(format!("party {from} serves party {to} by {need:?} on {t:?}, which it has in no reading"))
    }

    /// `b`, made by one who signs what it likes, came to be at `now`, whatever time it says.
    ///
    /// So what a party that is out signs as of before gives nothing here: nobody had it before it was out.
    pub fn forged(&mut self, b: &CommitBlob, now: Ts) {
        self.made(b);
        if let Some(a) = self.log.acts.get_mut(&b.id()) {
            a.ts = a.ts.max(now);
        }
    }

    /// Party `from` names `u` to party `to`, or gives it an entry of it that all may read, at `now`: what is wrong
    /// with that. A log is for who has a role on a thing that reaches the actor, so far as `from` had heard
    /// (spec/sync-judgement.md §2 Logs).
    pub fn named(&self, from: usize, to: usize, u: &osis_blob::Unit, need: Role, now: Ts) -> Option<String> {
        // the write that ends a role goes to whom it ends it for, as it was the moment before
        let before = Ts::make(osis_base::Time(now.wall_ms().0.saturating_sub(1)), 0xffff).unwrap_or(now);
        let served = |t: &Tid, need| self.served(from, to, t, need, now).filter(|_| self.served(from, to, t, need, before).is_some());
        let wrong = served(&u.tid, need)?;
        let by = self.parties[from].node?;
        let shows = |t: &Tid, ts| self.log.reaches(t, &u.tid, &Origin { on: *t, ts, by, after: self.log.quiets.len() }, &mut BTreeSet::new(), false);
        let used = || self.log.admins.keys().any(|t| *t != u.tid && (shows(t, now) || shows(t, before)) && served(t, Role::Sync).is_none());
        (u.kind != osis_blob::UnitKind::Log || !used()).then(|| format!("{wrong}: {:?}", u.kind))
    }

    /// Party `from` asks party `to` for the log of `m` at `now`: what is wrong with that. Only for a thing `to` has a role
    /// on which names `m`, or something whose log does (spec/sync-opens.md §4 Naming).
    pub fn asked(&self, from: usize, to: usize, m: &Tid, now: Ts) -> Option<String> {
        let before = Ts::make(osis_base::Time(now.wall_ms().0.saturating_sub(1)), 0xffff).unwrap_or(now);
        let served = |t: &Tid| [now, before].iter().any(|at| self.served(from, to, t, Role::Sync, *at).is_none());
        let of = self.log.admins.keys().any(|t| self.log.names(t, m, now) && served(t));
        (!of && !served(m)).then(|| format!("party {from} asks party {to} for the log of {m:?}, which nothing it has names"))
    }

    /// Party `from` shows party `to` role commit `c` for `t`, as what ended a role there or gives one: what is wrong
    /// with that. One with a role on `t` is shown it, and the logs of the actors `t` reaches; one whose role ended what
    /// came up to that end and nothing since; one that never had any, nothing (spec/sync-opens.md §6).
    pub fn shown(&self, from: usize, to: usize, t: &Tid, c: &CommitId, now: Ts) -> Option<String> {
        let act = self.log.acts.get(c).filter(|a| !self.log.hostile.contains(&a.by))?;
        let by = self.parties[from].node?;
        let at = Origin { on: *t, ts: now, by, after: self.log.quiets.len() };
        let sides: BTreeSet<Option<Tid>> = [None].into_iter().chain(self.log.readings(&by)).collect();
        // when the last of the ways of `who` to `t` ended
        let ended = |who: &BTreeSet<Actor>| {
            let ways = sides.iter().flat_map(|s| self.log.lost_ways(*s, who, &at, Role::Sync).into_iter().map(move |w| (*s, w)));
            ways.flat_map(|(side, (way, _, lost))| lost.into_iter().filter_map(move |(i, a)| Some(self.log.ended_by(side, &way[i], &a, now)?.1.ts)).collect::<Vec<_>>()).max()
        };
        if self.served(from, to, t, Role::Sync, now).is_none() {
            return if act.on == *t { None } else { self.named(from, to, &osis_blob::Unit::log(act.on), Role::Sync, now) };
        }
        match ended(&self.parties[to].actors) {
            None => Some(format!("party {from} tells party {to} of roles on {t:?}, where it never had one")),
            Some(end) => (act.ts > end).then(|| format!("party {from} shows party {to}, whose role on {t:?} ended, a role commit made since on {:?}", act.on)),
        }
    }

    /// The role party `p` has on `t` at `now`, in the reading that trusts `side`. Of a role commit one that lies signs,
    /// what it grants counts only where `p` holds its grants (`Log::granted`): it is the liar's to hand over or keep,
    /// and a header alone grants nobody (spec/sync-judgement.md §2 Logs, Judged).
    pub fn role(&self, p: usize, t: &Tid, side: Option<Tid>, now: Ts) -> Option<Role> {
        let mut log = self.log.clone();
        for (_, a) in log.acts.iter_mut().filter(|(c, a)| self.log.hostile.contains(&a.by) && !self.log.granted.contains(&(p, **c))) {
            a.gives.clear();
        }
        log.replay(side, now, |_, _| ()).role(&self.parties[p].actors, t, now).map(|g| g.role)
    }

    /// Whether `by` could ever write `t`.
    pub fn wrote(&self, t: &Tid, by: &Tid, now: Ts) -> bool {
        let who = self.parties.iter().find(|p| p.node == Some(*by)).map(|p| &p.actors);
        who.is_some_and(|who| self.log.walk(None, now, false, |_, _| ()).role(who, t, now).is_some_and(|g| g.role >= Role::Write))
    }

    /// Whether party `p` opens any part of `c`.
    pub fn opens_of(&self, p: usize, c: &CommitId) -> bool {
        self.parties[p].opens.range(Item::Part(*c, 0)..=Item::Part(*c, usize::MAX)).next().is_some()
    }
}

/// A role commit, as it reads in the clear.
#[derive(Clone)]
struct Act {
    ts: Ts,
    /// Who signed it, as what.
    by: Tid,
    key: Option<KeyActorId>,
    on: Tid,
    ends: Vec<Actor>,
    closes: bool,
    gives: BTreeMap<Actor, ct::Grant>,
    /// Whether it makes a key.
    rotates: bool,
    names: Vec<CommitId>,
    /// The grants of the path it states, each by its actor and the thing it is on.
    hops: Vec<(Actor, Tid)>,
    /// Of a removal that keeps what its writer had received: what it names so.
    list: Option<BTreeSet<CommitId>>,
    /// The things the path it states goes through.
    path: Vec<Tid>,
    after: usize,
}

impl Act {
    fn of(h: &Header, on: Tid, after: usize) -> Act {
        let r = h.role.clone().unwrap_or_default();
        let mut way = vec![h.author];
        if let osis_commit::Paths::One(p) = &h.path {
            way.extend(p.to(&on));
        }
        way.push(on);
        let hops = way.windows(2).map(|w| (Actor::Thing(w[0]), w[1])).chain(h.key.map(|k| (Actor::Key(k), h.author))).collect();
        let list = h.frontier.as_ref().map(|f| f.iter().copied().collect());
        let path = match &h.path {
            osis_commit::Paths::One(p) => p.things.clone(),
            _ => Vec::new(),
        };
        Act { path, ts: h.ts, by: h.author, key: h.key, on, names: r.names().copied().collect(), hops, list, ends: r.ends, closes: r.closes, gives: BTreeMap::new(), rotates: false, after }
    }
}

/// What a grant gives: its role, until when, and from when its actor may read (always, where none).
#[derive(Clone, Copy)]
struct Given {
    role: Role,
    until: Option<osis_base::Time>,
    may_grant: bool,
    since: Option<Ts>,
}

/// Who holds what on what, at a point.
#[derive(Clone, Default)]
struct Roster {
    on: BTreeMap<Tid, BTreeMap<Actor, Given>>,
    /// The things with keys of their own.
    keyed: BTreeSet<Tid>,
    /// The things that hold no role any more.
    closed: BTreeSet<Tid>,
}

/// What held when the world came to rest.
#[derive(Clone)]
struct Quiet {
    links: BTreeSet<(usize, usize)>,
    now: Ts,
}

/// Who held which role when, from the role commits alone. Its own small reading of them: a commit stands where
/// its author may make it by those that stand before it, in the order of their stamps. Of two who removed each
/// other unheard, each stands in a reading of its own.
#[derive(Clone, Default)]
pub struct Log {
    acts: BTreeMap<CommitId, Act>,
    admins: BTreeMap<Tid, Actor>,
    /// The things minted with a thing.
    derived: Vec<Tid>,
    /// The content written; and per thing whom its paths go through.
    wrote: Vec<Origin>,
    written: BTreeMap<Tid, BTreeSet<Tid>>,
    /// Per thing, the thing actors a box of one of its keys was ever sealed to.
    boxed: BTreeSet<(Tid, Tid)>,
    quiets: Vec<Quiet>,
    /// When each party was given each role commit, where the world says.
    given: BTreeMap<(usize, CommitId), Ts>,
    parties: Vec<BTreeSet<Actor>>,
    /// The nodes that write what no honest one does: what they write is theirs to give away.
    pub hostile: BTreeSet<Tid>,
    /// Two used one single-use link: whichever won, what the link's key signed stands here.
    pub raced: bool,
    /// Whose side a node took in every fork, by its thing.
    pub sides: BTreeMap<Tid, Tid>,
    /// Of the role commits the hostile sign, those whose grants each party holds.
    pub granted: BTreeSet<(usize, CommitId)>,
}

impl Log {
    /// Whom `a` is signed as: the key actor it names, which has what its grants give, else the thing whose own key it is.
    fn signs_as(&self, a: &Act) -> BTreeSet<Actor> {
        let thing = (a.key.is_none() || self.raced).then_some(Actor::Thing(a.by));
        a.key.map(Actor::Key).into_iter().chain(thing).collect()
    }

    fn minted(&mut self, t: Tid, r: &CreationRecord) {
        if self.admins.insert(t, r.actor()).is_none() && r.actor().thing().is_some() {
            self.derived.push(t);
        }
    }

    fn rests(&mut self, links: &BTreeSet<(usize, usize)>, now: Ts) {
        self.quiets.push(Quiet { links: links.clone(), now });
    }

    /// Party `p` was given `c` at `now`.
    pub fn gave(&mut self, p: usize, c: CommitId, now: Ts) {
        self.given.entry((p, c)).or_insert(now);
    }

    /// Whether the writer of `c` had heard of `of`.
    fn heard(&self, c: &CommitId, of: &CommitId) -> bool {
        let mut seen = BTreeSet::new();
        let mut go = vec![*c];
        while let Some(c) = go.pop() {
            if seen.insert(c) {
                go.extend(self.acts.get(&c).into_iter().flat_map(|a| a.names.iter().copied()));
            }
        }
        seen.contains(of)
    }

    /// Pairs of acts whose authors end each other as admins, by themselves or by an actor they read, neither having
    /// heard the other.
    fn crossed(&self) -> Vec<(CommitId, CommitId)> {
        let ends = |a: &Act, b: &Act, r: &Roster| {
            let by: BTreeSet<Actor> = [Actor::Thing(b.by)].into();
            let admin = |r: &Roster| r.role(&by, &a.on, b.ts).is_some_and(|x| x.role == Role::Admin);
            let mut then = r.clone();
            then.on.entry(a.on).or_default().retain(|x, _| !a.ends.contains(x));
            admin(r) && !admin(&then)
        };
        let mut out = Vec::new();
        let acts: Vec<_> = self.acts.iter().filter(|(_, a)| !a.ends.is_empty()).collect();
        for (n, (i, a)) in acts.iter().enumerate() {
            for (j, b) in acts.iter().skip(n + 1).filter(|(_, b)| a.on == b.on && a.by != b.by) {
                if self.heard(i, j) || self.heard(j, i) {
                    continue;
                }
                let first = a.ts.min(b.ts);
                let before = self.walk_but(&[**i, **j].into(), first, true, |_, _| ());
                if ends(a, b, &before) && ends(b, a, &before) {
                    out.push((**i, **j));
                }
            }
        }
        out
    }

    /// The rosters in the reading that trusts `side`, after each act that stands, oldest first, up to `to`.
    fn replay(&self, side: Option<Tid>, to: Ts, each: impl FnMut(&(&CommitId, &Act), &Roster)) -> Roster {
        self.walk(side, to, true, each)
    }

    /// `replay`, or where not `ends` as if nothing given had ever ended.
    fn walk(&self, side: Option<Tid>, to: Ts, ends: bool, each: impl FnMut(&(&CommitId, &Act), &Roster)) -> Roster {
        let fallen: BTreeSet<CommitId> = side.iter().flat_map(|s| self.crossed().into_iter().filter_map(|(a, b)| if self.acts[&a].by == *s { Some(b) } else { (self.acts[&b].by == *s).then_some(a) })).collect();
        self.walk_but(&fallen, to, ends, each)
    }

    /// Whether `a`, the `n`th of `acts`, by which its author ends `e` as an admin, takes its own power with it: it has
    /// it by what rests on `e`'s grant and its list does not keep (spec/validity.md §1.5). Such a one ends nothing.
    fn unmakes_itself(&self, acts: &[(&CommitId, &Act)], n: usize, a: &Act, e: &Actor) -> bool {
        let Some(list) = &a.list else { return false };
        let goes = |(c, x): &(&CommitId, &Act)| x.hops.contains(&(*e, a.on)) && !list.contains(c) && !(x.gives.is_empty() && x.ends.is_empty());
        let gone: BTreeSet<CommitId> = acts[..n].iter().filter(|x| goes(x)).map(|x| *x.0).collect();
        if gone.is_empty() {
            return false;
        }
        let before: BTreeSet<CommitId> = acts[..n].iter().map(|x| *x.0).filter(|c| !gone.contains(c)).collect();
        let but = self.acts.keys().filter(|c| !before.contains(c)).copied().collect();
        let by: BTreeSet<Actor> = [Actor::Thing(a.by)].into_iter().chain(a.key.map(Actor::Key)).collect();
        self.walk_but(&but, a.ts, true, |_, _| ()).role(&by, &a.on, a.ts).is_none_or(|x| x.role < Role::Admin)
    }

    /// `walk` of all acts but `fallen`.
    fn walk_but(&self, fallen: &BTreeSet<CommitId>, to: Ts, ends: bool, mut each: impl FnMut(&(&CommitId, &Act), &Roster)) -> Roster {
        let mut r = Roster::default();
        for (t, a) in &self.admins {
            r.on.entry(*t).or_default().insert(*a, Given { role: Role::Admin, until: None, may_grant: false, since: None });
        }
        let mut acts: Vec<(&CommitId, &Act)> = self.acts.iter().filter(|(c, a)| a.ts <= to && !fallen.contains(c)).collect();
        acts.sort_by_key(|(c, a)| (a.ts, a.by, **c));
        for (n, (_, a)) in acts.iter().enumerate() {
            let by = self.signs_as(a);
            let has = r.role(&by, &a.on, a.ts);
            let admin = has.is_some_and(|x| x.role == Role::Admin);
            let writes = has.is_some_and(|x| x.role >= Role::Write);
            let on = r.on.entry(a.on).or_default();
            // one's own that leaves a lower role; one that leaves no less does nothing (spec/permissions.md §2.3)
            let own: BTreeMap<Actor, bool> = a.ends.iter().filter(|e| !admin && by.contains(e)).map(|e| (*e, a.gives.get(e).is_none_or(|g| on.get(e).is_some_and(|o| g.role < o.role)))).collect();
            for e in &a.ends {
                // an admin's, one's own, or one that ran out
                if ends && (admin && !self.unmakes_itself(&acts, n, a, e) || own.get(e) == Some(&true) || writes && on.get(e).is_some_and(|g| g.over(a.ts))) {
                    on.remove(e);
                }
            }
            for (who, g) in &a.gives {
                let from = has.and_then(|x| x.since);
                let new = Given { role: g.role, until: g.until.filter(|_| ends), may_grant: g.may_grant, since: if g.floor.is_some_and(|f| f > 0) { Some(a.ts) } else { from } };
                let old = on.get(who).copied().filter(|g| !g.over(a.ts));
                // a grant takes nothing away that its header does not say it ends
                if (admin || ends && own.get(who) == Some(&true) || has.is_some_and(|x| x.may_grant && g.role <= x.role)) && old.is_none_or(|o| o.role <= g.role) {
                    on.insert(*who, Given { since: old.map_or(new.since, |o| o.since.and(new.since).map(|s| s.min(o.since.unwrap_or(s)))), ..new });
                }
            }
            if ends && a.closes && admin {
                r.closed.insert(a.on);
            }
            if a.rotates && writes {
                r.keyed.insert(a.on);
            }
            each(&acts[n], &r);
        }
        r
    }

    /// The readings a writer may have been in.
    fn readings(&self, by: &Tid) -> Vec<Option<Tid>> {
        let crossed = self.crossed();
        if crossed.is_empty() {
            return vec![None];
        }
        match self.sides.get(by) {
            Some(s) => vec![Some(*s)],
            None => crossed.iter().flat_map(|(a, b)| [Some(self.acts[a].by), Some(self.acts[b].by)]).collect::<BTreeSet<_>>().into_iter().collect(),
        }
    }

    /// Why the party that is `who` may not open `o`, if it may not.
    fn wrong(&self, who: &BTreeSet<Actor>, o: &Origin) -> Option<String> {
        if self.hostile.contains(&o.by) {
            return None;
        }
        let by: BTreeSet<Actor> = [Actor::Thing(o.by)].into();
        let mut why = None;
        // the readings its writer may have written in; one no reading gives the right, in any
        let sides = self.readings(&o.by);
        let wrote = |side: &Option<Tid>| self.replay(*side, o.ts, |_, _| ()).role(&by, &o.on, o.ts).is_some_and(|x| x.role >= Role::Write);
        let some = sides.iter().any(wrote);
        for side in sides.into_iter().filter(|s| !some || wrote(s)) {
            let mut may = false;
            // by one way alone: one that gives sync and all of history adds nothing to one that reads from a point on
            let reads = |r: &Roster, at: Ts| r.ways(who, &o.on, at).iter().any(|(_, x)| x.role >= Role::Read && x.since.is_none_or(|s| s <= o.ts));
            let then = self.replay(side, o.ts, |_, _| ());
            may |= reads(&then, o.ts);
            self.replay(side, Ts::MAX, |(_, a), r| may |= a.ts >= o.ts && reads(r, a.ts));
            if may || self.excused(side, who, o) {
                return None;
            }
            why = Some(format!("in the reading of {side:?} it does not read it then, nor since"));
        }
        why
    }

    /// Whether `who` reads `o` through a window issues/removed-party-reads-until-actors-rotate.md names: by a way
    /// it lost, each loss on it one that had not reached whoever wrote `o`, or a later grant or key above it.
    fn excused(&self, side: Option<Tid>, who: &BTreeSet<Actor>, o: &Origin) -> bool {
        let later = self.acts.values().filter(|a| a.ts > o.ts && (a.rotates || !a.gives.is_empty())).map(|a| Origin { on: o.on, ts: a.ts, by: a.by, after: a.after });
        [o.clone()].into_iter().chain(later).any(|at| {
            self.lost_ways(side, who, &at, Role::Read).iter().any(|(way, since, lost)| since.is_none_or(|s| s <= o.ts) && lost.iter().all(|(i, a)| !self.reached(side, way, *i, a, &at)))
        })
    }

    /// Whether `who` had `need` by a way it lost, each loss on it one that `o`'s author had not heard of.
    fn unheard(&self, side: Option<Tid>, who: &BTreeSet<Actor>, o: &Origin, need: Role) -> bool {
        self.lost_ways(side, who, o, need).iter().any(|(way, _, lost)| {
            lost.iter().all(|(i, a)| self.ended_by(side, &way[*i], a, o.ts).is_some_and(|x| self.party(&o.by).is_some_and(|w| !self.heard_by(side, way, *i, Some(x), o.ts, o.after).contains(&w))))
        })
    }

    /// The ways `who` once had to `o`'s thing at `need`, from when each reads, with the hops of each that `o` finds
    /// gone, by the place of their thing and their actor.
    #[allow(clippy::type_complexity)]
    fn lost_ways(&self, side: Option<Tid>, who: &BTreeSet<Actor>, o: &Origin, need: Role) -> Vec<(Vec<Tid>, Option<Ts>, Vec<(usize, Actor)>)> {
        let then = self.replay(side, o.ts, |_, _| ());
        let ever = self.walk(side, o.ts, false, |_, _| ());
        let stands = |t: &Tid, a: &Actor| then.on.get(t).and_then(|g| g.get(a)).is_some_and(|g| !g.over(o.ts) && g.role >= need) && a.thing().is_none_or(|m| !then.closed.contains(&m));
        ever.ways(who, &o.on, o.ts).into_iter().filter(|x| x.1.role >= need).filter_map(|(way, x)| {
            let hops = way.iter().enumerate().filter_map(|(i, t)| Some((i, match way.get(i + 1) {
                Some(m) => Actor::Thing(*m),
                None => *ever.on.get(t)?.keys().find(|a| who.contains(a))?,
            })));
            let lost: Vec<_> = hops.filter(|(i, a)| !stands(&way[*i], a)).collect();
            (!lost.is_empty()).then_some((way, x.since, lost))
        }).collect()
    }

    /// Whether `t` reaches `m`, as far as `o`'s author had heard (spec/sync-judgement.md §2 Logs, Reach): `m` is on its
    /// record chain, on the path of a commit of it or signs one, is granted a role on it in a reading `o`'s author
    /// answers by (every `until` disregarded, one whose end it had not heard of standing), or is so reached by what
    /// those reach as their logs show them (`log`): a log shows the grants of the paths of its role commits alone.
    fn reaches(&self, t: &Tid, m: &Tid, o: &Origin, seen: &mut BTreeSet<Tid>, log: bool) -> bool {
        if t == m {
            return true;
        }
        if !seen.insert(*t) {
            return false;
        }
        let mut next: BTreeSet<Tid> = self.admins.get(t).and_then(Actor::thing).into_iter().collect();
        next.extend(self.acts.values().filter(|a| a.on == *t).flat_map(|a| a.path.iter().copied().chain([a.by])));
        if !log {
            // what content was signed through, its evidence and its stamps'; whom its boxes name, of a key spent or not
            next.extend(self.written.get(t).into_iter().flatten().copied());
            next.extend(self.boxed.range((*t, Tid::from_bytes([0; 15]))..=(*t, Tid::from_bytes([0xff; 15]))).map(|x| x.1));
            // a store serves every side of a fork
            for side in [None].into_iter().chain(self.readings(&o.by)).collect::<BTreeSet<_>>() {
                let ever = self.walk(side, o.ts, false, |_, _| ());
                let then = self.replay(side, o.ts, |_, _| ());
                let at = Origin { on: *t, ..o.clone() };
                let stands = |a: &Actor| then.on.get(t).is_some_and(|g| g.contains_key(a)) || !self.reached_by(side, &[*t], 0, a, &at);
                next.extend(ever.on.get(t).into_iter().flat_map(|g| g.keys()).filter(|a| stands(a)).filter_map(Actor::thing));
            }
        }
        next.extend(self.divide(t, o.ts));
        next.remove(t);
        next.iter().any(|y| self.reaches(y, m, o, seen, true))
    }

    /// Whether `t` names `m` by `now`, on its roster or in a path of what is written there, or so names a thing whose log
    /// does.
    fn names(&self, t: &Tid, m: &Tid, now: Ts) -> bool {
        let (mut seen, mut go) = (BTreeSet::from([*t]), vec![*t]);
        while let Some(x) = go.pop() {
            let acts = self.acts.values().filter(|a| a.on == x);
            let mut next: BTreeSet<Tid> = acts.clone().flat_map(|a| a.path.iter().copied().chain([a.by])).chain(self.admins.get(&x).and_then(Actor::thing)).collect();
            next.extend(acts.clone().flat_map(|a| &a.ends).filter_map(Actor::thing));
            if x == *t {
                next.extend(acts.flat_map(|a| a.gives.keys()).filter_map(Actor::thing).chain(self.written.get(t).into_iter().flatten().copied()));
            }
            next.extend(self.divide(&x, now));
            go.extend(next.into_iter().filter(|y| seen.insert(*y)));
        }
        seen.contains(m)
    }

    /// Each actor of `t` that a fork in it, or in one it reads through, gives two sides: they divide the keys of `t`.
    fn divide(&self, t: &Tid, now: Ts) -> Vec<Tid> {
        let ever = self.walk(None, now, false, |_, _| ());
        let on = |x: &Tid| ever.on.get(x).into_iter().flat_map(|g| g.keys()).filter_map(Actor::thing).collect::<Vec<_>>();
        let forked: BTreeSet<Tid> = self.crossed().into_iter().map(|(a, _)| self.acts[&a].on).collect();
        on(t).into_iter().filter(|y| {
            let (mut known, mut go) = (BTreeSet::from([*y]), vec![*y]);
            while let Some(x) = go.pop() {
                go.extend(on(&x).into_iter().filter(|z| known.insert(*z)));
            }
            !known.is_disjoint(&forked)
        }).collect()
    }

    /// Whether `o`'s author had heard that `a`'s grant on the `i`th thing of `way` ended.
    fn reached_by(&self, side: Option<Tid>, way: &[Tid], i: usize, a: &Actor, o: &Origin) -> bool {
        self.ended_by(side, &way[i], a, o.ts).is_none_or(|x| self.party(&o.by).is_none_or(|w| self.heard_by(side, way, i, Some(x), o.ts, o.after).contains(&w)))
    }

    fn party(&self, by: &Tid) -> Option<usize> {
        self.parties.iter().position(|p| p.contains(&Actor::Thing(*by)))
    }

    /// The last act by `to` that took `a`'s grant on `t` down, or closed `a`: not one that came to nothing.
    fn ended_by(&self, side: Option<Tid>, t: &Tid, a: &Actor, to: Ts) -> Option<(&CommitId, &Act)> {
        let (mut was, mut by) = (self.admins.get(t).filter(|x| *x == a).map(|_| Role::Admin), None);
        self.replay(side, to, |(c, x), r| {
            let is = r.on.get(t).and_then(|g| g.get(a)).filter(|_| a.thing().is_none_or(|m| !r.closed.contains(&m)));
            // a removal that says retain leaves one that is over
            let left = is.filter(|g| !g.over(x.ts)).map(|g| g.role);
            if left < was && (x.on == *t && x.ends.contains(a) || x.closes && Some(x.on) == a.thing()) {
                by = Some(**c);
            }
            was = is.map(|g| g.role);
        });
        self.acts.get_key_value(&by?)
    }

    /// Who had heard by `at`, the `to`th quiet past, of `act` on the `i`th thing of `way`: its author, unless hostile
    /// (what it signs its node may never take), whoever was given it, and at each quiet whoever is linked to one who had,
    /// both holding that thing or one above it. What ran out by the clock is known to all.
    fn heard_by(&self, side: Option<Tid>, way: &[Tid], i: usize, act: Option<(&CommitId, &Act)>, at: Ts, to: usize) -> BTreeSet<usize> {
        let Some((id, act)) = act else { return (0..self.parties.len()).collect() };
        let mut heard: BTreeSet<usize> = self.party(&act.by).filter(|_| !self.hostile.contains(&act.by)).into_iter().collect();
        heard.extend((0..self.parties.len()).filter(|n| self.given.get(&(*n, *id)).is_some_and(|t| *t < at)));
        for q in self.quiets.get(act.after..to).unwrap_or_default() {
            let r = self.replay(side, q.now, |_, _| ());
            let holds = |n: usize, t: &Tid| r.role(&self.parties[n], t, q.now).is_some();
            let near = |n: usize, m: usize| q.links.contains(&(n, m)) && way[..=i].iter().any(|t| holds(n, t) && holds(m, t));
            while let Some(m) = (0..self.parties.len()).find(|m| !heard.contains(m) && heard.iter().any(|n| near(*n, *m))) {
                heard.insert(m);
            }
        }
        heard
    }

    /// Whether the loss of `a`'s grant on the `i`th thing of `way` has reached who wrote `o`: where it has
    /// heard of it, and every actor between has a writer that had, and came to rest since, to give it a new key.
    /// Where the loss brought no key itself, so has the actor it is of; where it is by the clock, one who may end
    /// the grant must act.
    fn reached(&self, side: Option<Tid>, way: &[Tid], i: usize, a: &Actor, o: &Origin) -> bool {
        let t = &way[i];
        let is = |by: &BTreeSet<Actor>, r: &Roster, t: &Tid, role, at| r.role(by, t, at).is_some_and(|x| x.role >= role);
        let then = self.replay(side, o.ts, |_, _| ());
        let ran_out = then.on.get(t).and_then(|g| g.get(a)).filter(|g| g.over(o.ts)).copied();
        let ender = if ran_out.is_some_and(|g| g.role == Role::Admin) { Role::Admin } else { Role::Write };
        let act = self.ended_by(side, t, a, o.ts).filter(|_| ran_out.is_none());
        if i == 0 && ran_out.is_some() {
            // whoever writes next and may end it does
            let over = |x: &&Origin| ran_out.is_some_and(|g| g.over(x.ts));
            return self.wrote.iter().filter(over).chain([o]).any(|x| x.on == *t && x.ts <= o.ts && is(&[Actor::Thing(x.by)].into(), &then, t, ender, o.ts));
        }
        let keyless = i > 0 && act.is_none_or(|x| !x.1.rotates);
        let between: Vec<(Tid, Role)> = way.iter().take(i).skip(1).map(|t| (*t, Role::Write)).chain(keyless.then_some((*t, ender))).collect();
        let from = act.map_or(0, |x| x.1.after);
        let turned = |t: &Tid, role: Role| (from..o.after).any(|n| {
            let q = &self.quiets[n];
            let r = self.replay(side, q.now, |_, _| ());
            let here = |n: &usize| q.links.iter().any(|(x, _)| x == n);
            ran_out.is_none_or(|g| g.over(q.now)) && self.heard_by(side, way, i, act, q.now, n + 1).iter().any(|n| here(n) && is(&self.parties[*n], &r, t, role, q.now))
        });
        let Some(w) = self.party(&o.by) else { return true };
        self.heard_by(side, way, i, act, o.ts, o.after).contains(&w) && between.iter().all(|(t, role)| is(&self.parties[w], &then, t, *role, o.ts) || turned(t, *role))
    }
}

impl Given {
    fn over(&self, at: Ts) -> bool {
        self.until.is_some_and(|u| u <= at.wall_ms())
    }
}

impl Roster {
    /// What whoever is all of `who` holds on `t`: the greatest role of any way there, with the earliest it may
    /// read from by one that reads.
    fn role(&self, who: &BTreeSet<Actor>, t: &Tid, at: Ts) -> Option<Given> {
        self.ways(who, t, at).into_iter().map(|w| w.1).reduce(|a, b| Given {
            role: a.role.max(b.role),
            may_grant: a.may_grant || b.may_grant,
            since: match (a.role >= Role::Read, b.role >= Role::Read) {
                (true, false) => a.since,
                (false, true) => b.since,
                _ => a.since.zip(b.since).map(|(x, y)| x.min(y)),
            },
            until: None,
        })
    }

    /// Every way `who` has to `t`: the things on it, `t` first, and what it gives.
    fn ways(&self, who: &BTreeSet<Actor>, t: &Tid, at: Ts) -> Vec<(Vec<Tid>, Given)> {
        self.from(who, t, at, &mut Vec::new())
    }

    fn from(&self, who: &BTreeSet<Actor>, t: &Tid, at: Ts, on: &mut Vec<Tid>) -> Vec<(Vec<Tid>, Given)> {
        let mut out = Vec::new();
        // every grant of the way lets grant: an admin's, or one that says so
        let lets = |g: &Given| g.may_grant || g.role == Role::Admin;
        on.push(*t);
        if who.contains(&Actor::Thing(*t)) {
            out.push((on.clone(), Given { role: Role::Admin, until: None, may_grant: false, since: None }));
        }
        for (a, g) in self.on.get(t).into_iter().flatten().filter(|(a, g)| !g.over(at) && a.thing().is_none_or(|m| !self.closed.contains(&m))) {
            if who.contains(a) {
                out.push((on.clone(), *g));
            } else if let Some(m) = a.thing().filter(|m| !on.contains(m)) {
                // who has a role on an actor has what the actor has, up to its own role there
                for (way, x) in self.from(who, &m, at, on) {
                    // a thing with keys of its own gives its whole history to who reads what reads it
                    // (issues/history-less-grant.md)
                    let since = if self.keyed.contains(t) { g.since } else { x.since };
                    out.push((way, Given { role: g.role.min(x.role), may_grant: lets(g) && lets(&x), since, until: None }));
                }
            }
        }
        on.pop();
        out
    }
}

/// What part `ai` of `b` reads as.
pub fn read(b: &CommitBlob, ai: usize) -> Option<Value> {
    let mut interner = osis_crdt::Interner::new();
    let id = b.id();
    osis_commit::read_part_whole(&b.header, &id, ai, osis_crdt::Checked::verified(&b.part(ai)?.delta), &mut interner, None).ok()?.fragment().read()
}
