//! The ear: what each node could open of every ciphertext a world ever made, judged by the test's own script of who granted
//! whom, and who had heard of it. Nothing here asks a node what it holds, opens or thinks of a role.
//!
//! - **Reach** (`Ear::reach`): a party starts from the key of its node's actor alone, and is taken to have every role commit in the
//!   clear, every succession with what it tells, sealed, and every blob: what a blind store or a network gives up is nobody's protection. All that opens from there is its.
//! - **The script** (`Act`): the grants, revokes, things and actors the test made, in order, each with who has heard of it.
//! - **Judged** (`Ear::wrong`): a party opens a content commit only where, by what its writer had heard and goes by, it read the
//!   thing when that was written, or where it reads it at some time since; and one let in without history, nothing from before.
//! - What it does not tell: through an actor one let in without history may read from before, as it is meant (issues/design-pass.md).

use osis_base::{ActorId, ActingKeyId, BlobId, CommitId, Role, SuccessionId, Tid, Value};
use osis_blob::Wrap;
use osis_commit::{CommitBlob, Envelope, OpenedTold, Record, RecordId, SignedSuccession};
use osis_crypto::{ActingSecret, DataKey, SealSlot, Secret32};
use osis_schema::core_types as ct;
use osis_schema::{Codec, RawKey};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The pages of commits, by blob.
#[derive(Clone, Default)]
pub struct Pages(pub BTreeMap<BlobId, Vec<u8>>);

impl osis_crdt::PageSource for Pages {
    fn get(&mut self, l: &osis_base::Link) -> Result<Vec<u8>, osis_crdt::PageError> {
        let b = self.0.get(&l.blob).ok_or(osis_crdt::PageError::Missing)?;
        osis_blob::open(b, &Secret32::from_bytes(l.key)).map(|x| x.1.to_vec()).map_err(|_| osis_crdt::PageError::Corrupt)
    }
}

/// What part `ai` of `b` reads as.
pub fn read_paged(b: &CommitBlob, ai: usize, pages: &Pages) -> Option<Value> {
    let mut interner = osis_crdt::Interner::new();
    osis_commit::read_part_whole(&b.header, &b.id(), ai, osis_crdt::Checked::verified(&b.part(ai)?.delta), &mut interner, Some(&mut pages.clone())).ok()?.fragment().read()
}

/// What the test did.
#[derive(Clone, Debug)]
pub enum Act {
    /// A thing, with its admin.
    Thing(Tid, ActorId),
    /// An actor, of the thing.
    Actor(ActorId, Tid),
    /// On the thing, to the actor; none: a revoke.
    Role(Tid, ActorId, Option<Role>),
    /// A grant without history.
    Anew(Tid, ActorId, Role),
    /// A link's end on the thing: its actor and every join by it that whoever ended it had not received.
    End(Tid, BTreeSet<ActorId>),
}

#[derive(Clone, Default)]
pub struct Ear {
    /// Each with the nodes that have heard of it, and the commits that say it.
    acts: Vec<(Act, BTreeSet<usize>, BTreeSet<CommitId>)>,
    /// The acts a node does not go by, being on another side of a fork.
    pub falls: BTreeMap<usize, BTreeSet<usize>>,
    /// Every commit made, with its writer, how many acts there were, and which of them that one had heard of.
    commits: BTreeMap<CommitId, (CommitBlob, usize, usize, BTreeSet<usize>)>,
    blobs: BTreeMap<BlobId, (Wrap, Vec<u8>)>,
    /// The pages of role commits, in the clear beside them.
    pub pages: Pages,
    /// Every succession, and what each tells, sealed.
    records: BTreeMap<RecordId, Record>,
}

/// The secrets a party has: of actors, and symmetric ones.
#[derive(Default)]
struct Reach {
    actors: BTreeMap<ActingKeyId, ActingSecret>,
    keys: BTreeSet<[u8; 32]>,
    opens: BTreeSet<CommitId>,
}

impl Reach {
    fn actor(&mut self, s: ActingSecret) -> bool {
        self.actors.insert(s.id(), s).is_none()
    }
    /// A data key, with the roles secret it gives.
    fn data_key(&mut self, k: &DataKey) -> bool {
        self.keys.insert(*k.roles_secret().expose()) | self.keys.insert(*k.secret().expose())
    }
    /// The secret of a seal, where every key it is to is had. (Which these are is its writer's word: one that lies seals to
    /// nobody the more.)
    fn seal(&self, of: &[u8], key: &[u8; 32], actor: &ActorId, to: &BTreeSet<ActingKeyId>, sealed: &Value) -> Option<Secret32> {
        let to: Vec<ActingKeyId> = to.iter().copied().collect();
        let with: Vec<_> = to.iter().map(|k| Some(self.actors.get(k)?.kem())).collect::<Option<_>>()?;
        osis_crypto::open_seal(&SealSlot { of, key, actor, to: &to }, &with, sealed).ok()
    }
    fn seeds(&mut self, s: &ct::Seeds) -> bool {
        let found: Vec<Secret32> = s.seals.iter().filter(|(id, _)| !self.actors.contains_key(&id.key)).filter_map(|(id, x)| self.seal(id.of.as_bytes(), &id.key.0, &id.to, &x.keys, &x.sealed)).collect();
        let found = found.into_iter().chain(s.earlier.values().map(|b| Secret32::from_bytes(*b)));
        found.map(|s| ActingSecret::from_seed(&s)).collect::<Vec<_>>().into_iter().fold(false, |any, s| self.actor(s) | any)
    }
    /// What `s` tells, `sealed`.
    fn told(&self, s: &SignedSuccession, sealed: &[u8]) -> Option<OpenedTold> {
        self.try_all(|k| s.open_told(sealed, &DataKey::new(k.clone())).ok().flatten())
    }
    /// What `f` gives of the first key it opens by.
    fn try_all<T>(&self, f: impl Fn(&Secret32) -> Option<T>) -> Option<T> {
        self.keys.iter().find_map(|k| f(&Secret32::from_bytes(*k)))
    }
}

impl Ear {
    /// Which act it is.
    pub fn did(&mut self, by: usize, a: Act) -> usize {
        self.acts.push((a, [by].into(), BTreeSet::new()));
        self.acts.len() - 1
    }

    pub fn acts(&self) -> usize {
        self.acts.len()
    }

    /// Whether node `i` has heard of a grant on `t` to `a`.
    pub fn knows(&self, i: usize, t: &Tid, a: &ActorId) -> bool {
        self.acts.iter().any(|x| x.1.contains(&i) && matches!(&x.0, Act::Role(on, to, Some(_)) if on == t && to == a))
    }

    /// Node `i` hears all that nodes `from` have.
    pub fn heard(&mut self, i: usize, from: &BTreeSet<usize>) {
        self.acts.iter_mut().filter(|a| !a.1.is_disjoint(from)).for_each(|a| _ = a.1.insert(i));
    }

    /// Node `i` hears what commits `all` say.
    pub fn told(&mut self, i: usize, all: &BTreeSet<CommitId>) {
        self.acts.iter_mut().filter(|a| !a.2.is_disjoint(all)).for_each(|a| _ = a.1.insert(i));
    }

    /// The last act was said by commit `c`.
    pub fn said(&mut self, c: CommitId) {
        self.acts.iter_mut().last().into_iter().for_each(|a| _ = a.2.insert(c));
    }

    /// Every commit made.
    pub fn all(&self) -> impl Iterator<Item = &CommitBlob> {
        self.commits.values().map(|x| &x.0)
    }

    pub fn has(&self, c: &CommitId) -> bool {
        self.commits.contains_key(c)
    }

    /// Whether it has every part of `c`: what one node's copy lacks another's may have.
    pub fn whole(&self, c: &CommitId) -> bool {
        self.commits.get(c).is_some_and(|x| x.0.parts.len() == x.0.header.aspects.len())
    }

    pub fn made(&mut self, by: usize, b: CommitBlob) {
        if let Some(x) = self.commits.get_mut(&b.id()) {
            let new: Vec<_> = b.parts.into_iter().filter(|p| !x.0.parts.iter().any(|q| q.ai == p.ai)).collect();
            x.0.parts.extend(new);
            return;
        }
        let heard = self.acts.iter().enumerate().filter(|(_, a)| a.1.contains(&by)).map(|x| x.0).collect();
        self.commits.insert(b.id(), (b, by, self.acts.len(), heard));
    }

    pub fn hears(&mut self, id: BlobId, wrap: &Wrap, bytes: &[u8]) {
        self.blobs.entry(id).or_insert_with(|| (*wrap, bytes.to_vec()));
    }

    pub fn knows_record(&self, r: &RecordId) -> bool {
        self.records.contains_key(r)
    }

    /// Hears a record that some node holds.
    pub fn shown(&mut self, r: Record) {
        self.records.insert(r.id(), r);
    }

    /// What each succession tells, sealed.
    fn tells(&self) -> impl Iterator<Item = (&Arc<SignedSuccession>, &[u8])> {
        self.records.values().filter_map(|r| {
            let Record::Told(s, sealed) = r else { return None };
            let Some(Record::Succession(s)) = self.records.get(&RecordId::Succession(*s)) else { return None };
            Some((s, &sealed[..]))
        })
    }

    /// What whoever has `first` alone opens, the public's key beside it as everybody.
    fn reach(&self, first: &[ActingSecret]) -> Reach {
        let mut r = Reach::default();
        first.iter().chain([osis_crypto::public_key()]).for_each(|s| _ = r.actor(s.clone()));
        let things: Vec<Tid> = self.acts.iter().filter_map(|a| if let Act::Thing(t, _) = a.0 { Some(t) } else { None }).collect();
        let parts: Vec<(Tid, String, Value)> = self.commits.values().flat_map(|(b, ..)| b.parts.iter().filter_map(|p| {
            let a = b.header.aspects.get(p.ai).filter(|a| ct::is_role_aspect(a.ak.as_str()))?;
            Some((a.tid, a.ak.as_str().to_string(), read_paged(b, p.ai, &self.pages)?))
        })).collect();
        let sealed_to: BTreeMap<ct::SealId, BTreeSet<ActingKeyId>> = parts.iter().filter(|p| p.1 == "keys.0").filter_map(|p| ct::KEYS.decode(&p.2).ok()).flat_map(|k| k.sealed_to).collect();
        loop {
            let mut any = false;
            for t in &things {
                let derived: Vec<DataKey> = r.actors.values().map(|s| s.derive(t)).collect();
                derived.iter().for_each(|k| any |= r.data_key(k));
            }
            for (t, ak, v) in &parts {
                match ak.as_str() {
                    "secrets.0" => {
                        let Ok(s) = ct::SECRETS.decode(v) else { continue };
                        for (id, x) in &s.seals {
                            let k = sealed_to.get(id).and_then(|to| r.seal(t.as_bytes(), &id.key.0, &id.actor, to, x));
                            k.into_iter().for_each(|k| any |= r.data_key(&DataKey::new(k)));
                        }
                        for (at, h) in &s.history {
                            let n = h.sealed.len().saturating_sub(osis_crypto::aead::TAG_LEN) / 64;
                            let found = r.try_all(|k| osis_crypto::open_history(t, at, k, &h.nonce, n, &h.sealed).ok());
                            // (each as if a data key: one of roles alone gives nothing the more by it)
                            found.into_iter().flatten().for_each(|(_, k)| any |= r.data_key(&DataKey::new(k)));
                        }
                    }
                    "seeds.0" => {
                        for (id, x) in ct::Hidden::from_value(v).into_iter().flatten() {
                            let s = r.try_all(|k| osis_crypto::open_hidden(t, ak, &id, k, &x).ok()).and_then(|b| ct::Seeds::from_value(&Value::from_bytes(&b)?).ok());
                            s.iter().for_each(|s| any |= r.seeds(s));
                        }
                    }
                    _ => {}
                }
            }
            for (s, sealed) in self.tells() {
                let opened = r.told(s, sealed);
                opened.iter().for_each(|o| any |= r.seeds(&o.told.seeds));
            }
            if !any {
                break;
            }
        }
        for (id, (wrap, bytes)) in &self.blobs {
            let k = match wrap {
                Wrap::Open(w) => osis_crypto::read_open_wrap(w).ok().map(|x| x.0),
                Wrap::Sealed(w) => r.try_all(|k| osis_crypto::unwrap(k, id, w).ok()),
            };
            let Some(env) = k.and_then(|k| Envelope::decode(&osis_blob::open(bytes, &k).ok()?.1).ok()) else { continue };
            let c = env.id();
            if env.sections.iter().any(|s| r.try_all(|k| s.open(&c, k).ok().flatten()).is_some()) {
                r.opens.insert(c);
            }
        }
        r
    }

    /// Whether `who` reads what is written on `t` after the first `at` acts, itself or as an actor of what it reads, by those of the
    /// first `upto` acts that node `by` goes by, all of them or those of `heard` alone.
    fn reads(&self, who: &BTreeSet<ActorId>, t: &Tid, at: usize, upto: usize, by: usize, heard: Option<&BTreeSet<usize>>) -> bool {
        // each grant with the act from which on it reads
        let mut roles: BTreeMap<Tid, BTreeMap<ActorId, (Role, usize)>> = BTreeMap::new();
        let mut of: BTreeMap<Tid, BTreeSet<ActorId>> = BTreeMap::new();
        let falls = |n: &usize| self.falls.get(&by).is_some_and(|f| f.contains(n));
        for (n, (a, ..)) in self.acts.iter().enumerate().take(upto).filter(|(n, _)| !falls(n) && heard.is_none_or(|h| h.contains(n))) {
            match a {
                Act::Thing(t, admin) => drop(roles.entry(*t).or_default().insert(*admin, (Role::Admin, 0))),
                Act::Actor(f, a) => drop(of.entry(*a).or_default().insert(*f)),
                Act::Role(t, a, Some(r)) => {
                    let had = roles.entry(*t).or_default().entry(*a).or_insert((*r, 0));
                    had.0 = *r;
                }
                Act::Anew(t, a, r) => drop(roles.entry(*t).or_default().insert(*a, (*r, n + 1))),
                Act::Role(t, a, None) => drop(roles.entry(*t).or_default().remove(a)),
                Act::End(t, gone) => roles.entry(*t).or_default().retain(|a, _| !gone.contains(a)),
            }
        }
        let mut is = who.clone();
        loop {
            let reads = |r: &BTreeMap<ActorId, (Role, usize)>, at: usize| r.iter().any(|(a, (r, from))| *r >= Role::Read && *from <= at && is.contains(a));
            if roles.get(t).is_some_and(|r| reads(r, at)) {
                return true;
            }
            let more: BTreeSet<ActorId> = roles.iter().filter(|(_, r)| reads(r, usize::MAX)).flat_map(|(t, _)| of.get(t).into_iter().flatten().copied()).collect();
            if more.is_subset(&is) {
                return false;
            }
            is.extend(more);
        }
    }

    /// The content commits that whoever is `who` and has `first`, the keys of these, opens and never had a role to read, each as
    /// (writer, thing).
    pub fn wrong(&self, who: &BTreeSet<ActorId>, first: &[ActingSecret]) -> Vec<(CommitId, usize, Tid)> {
        let opens = self.reach(first).opens;
        opens.iter().filter_map(|c| {
            let (b, by, at, heard) = self.commits.get(c)?;
            let on: BTreeSet<Tid> = b.header.aspects.iter().filter(|a| !ct::is_role_aspect(a.ak.as_str()) && a.ak.as_str() != "created.0").map(|a| a.tid).collect();
            let may = |t: &Tid| self.reads(who, t, *at, *at, *by, Some(heard)) || (*at..=self.acts.len()).any(|n| self.reads(who, t, *at, n, *by, None));
            on.into_iter().find(|t| !may(t) && self.acts.iter().any(|a| matches!(a.0, Act::Thing(x, _) if x == *t))).map(|t| (*c, *by, t))
        }).collect()
    }

    /// Whether those who have `first`, sharing all they have, open content commit `c`.
    pub fn open_together(&self, first: impl IntoIterator<Item = ActingSecret>, c: &CommitId) -> bool {
        self.reach(&first.into_iter().collect::<Vec<_>>()).opens.contains(c)
    }

    /// Every key pair of an actor that whoever has `first` comes to: what it can sign with, whatever its node would.
    pub fn secrets(&self, first: &ActingSecret) -> Vec<ActingSecret> {
        self.reach(std::slice::from_ref(first)).actors.into_values().collect()
    }

    /// The data keys of `t` that whoever has `first` opens and that hide names or seeds there, oldest first.
    pub fn hiding(&self, first: &ActingSecret, t: &Tid) -> Vec<(osis_base::KeyId, Secret32)> {
        let r = self.reach(std::slice::from_ref(first));
        let mut out: BTreeMap<osis_base::KeyId, (osis_base::Ts, Secret32)> = BTreeMap::new();
        for (b, ..) in self.commits.values() {
            for p in &b.parts {
                let Some(a) = b.header.aspects.get(p.ai).filter(|a| a.tid == *t && matches!(a.ak.as_str(), "actor.0" | "seeds.0")) else { continue };
                for (id, x) in read_paged(b, p.ai, &self.pages).and_then(|v| ct::Hidden::from_value(&v).ok()).into_iter().flatten() {
                    if let Some(k) = r.keys.iter().find(|k| osis_crypto::open_hidden(t, a.ak.as_str(), &id, &Secret32::from_bytes(**k), &x).is_ok()) {
                        let e = out.entry(id).or_insert((b.header.ts, Secret32::from_bytes(*k)));
                        e.0 = e.0.min(b.header.ts);
                    }
                }
            }
        }
        let mut out: Vec<_> = out.into_iter().map(|(id, (ts, k))| (ts, id, k)).collect();
        out.sort_by_key(|x| (x.0, x.1));
        out.into_iter().map(|x| (x.1, x.2)).collect()
    }

    /// The content commits that whoever has `first` opens.
    pub fn opened(&self, first: &[ActingSecret]) -> BTreeSet<CommitId> {
        self.reach(first).opens
    }

    /// The successions of which what they tell opens to whoever has `first`.
    pub fn opens_told(&self, first: &[ActingSecret]) -> BTreeSet<SuccessionId> {
        let r = self.reach(first);
        self.tells().filter(|(s, sealed)| r.told(s, sealed).is_some()).map(|x| x.0.id()).collect()
    }

    /// Whether whoever has `first` opens content commit `c`.
    pub fn opens(&self, first: &[ActingSecret], c: &CommitId) -> bool {
        self.reach(first).opens.contains(c)
    }
}
