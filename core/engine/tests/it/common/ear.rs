//! The ear: what each node could open of every ciphertext a world ever made, judged by the test's own script of who granted
//! whom, and who had heard of it. Nothing here asks a node what it holds, opens or thinks of a role.
//!
//! - **Reach** (`Ear::reach`): a party starts from the key of its node root alone, and is taken to have every role commit in the
//!   clear and every blob: what a blind store or a network gives up is nobody's protection. All that opens from there is its.
//! - **The script** (`Act`): the grants, revokes, things and actors the test made, in order, each with who has heard of it.
//! - **Judged** (`Ear::wrong`): a party opens a content commit only where, by what its writer had heard, it read the thing when
//!   that was written, or where it reads it at some time since.

use osis_base::{ActorKeyId, BlobId, CommitId, Role, Tid, Value};
use osis_blob::Wrap;
use osis_commit::{CommitBlob, Envelope};
use osis_crypto::{ActorSecret, ReadKey, SealSlot, Secret32};
use osis_schema::core_types as ct;
use osis_schema::{Codec, RawKey};
use std::collections::{BTreeMap, BTreeSet};

/// What the test did.
#[derive(Clone, Debug)]
pub enum Act {
    /// A thing, with its admin.
    Thing(Tid, Tid),
    /// An actor, of the thing.
    Actor(Tid, Tid),
    /// On the thing, to the actor; none: a revoke.
    Role(Tid, Tid, Option<Role>),
}

#[derive(Clone, Default)]
pub struct Ear {
    /// Each with the nodes that have heard of it.
    acts: Vec<(Act, BTreeSet<usize>)>,
    /// Every commit made, with its writer and how many acts there were.
    commits: BTreeMap<CommitId, (CommitBlob, usize, usize)>,
    blobs: BTreeMap<BlobId, (Wrap, Vec<u8>)>,
}

/// The secrets a party has: of actors, and symmetric ones.
#[derive(Default)]
struct Reach {
    actors: BTreeMap<ActorKeyId, ActorSecret>,
    keys: BTreeSet<[u8; 32]>,
    opens: BTreeSet<CommitId>,
}

impl Reach {
    fn actor(&mut self, s: ActorSecret) -> bool {
        self.actors.insert(s.id(), s).is_none()
    }
    /// A read key, with the roles secret it gives.
    fn read_key(&mut self, k: &ReadKey) -> bool {
        self.keys.insert(*k.roles_secret().expose()) | self.keys.insert(*k.secret().expose())
    }
    /// The secret of a seal, where every key it is to is had. (Which these are is its writer's word: one that lies seals to
    /// nobody the more.)
    fn seal(&self, of: &Tid, key: &[u8; 32], actor: &Tid, to: &BTreeSet<ActorKeyId>, sealed: &Value) -> Option<Secret32> {
        let to: Vec<ActorKeyId> = to.iter().copied().collect();
        let with: Vec<_> = to.iter().map(|k| Some(self.actors.get(k)?.kem())).collect::<Option<_>>()?;
        osis_crypto::open_seal(&SealSlot { of, key, actor, to: &to }, &with, sealed).ok()
    }
    fn seeds(&mut self, s: &ct::Seeds) -> bool {
        let found: Vec<Secret32> = s.seals.iter().filter(|(id, _)| !self.actors.contains_key(&id.key)).filter_map(|(id, x)| self.seal(&id.of.0, &id.key.0, &id.to.0, &x.keys, &x.sealed)).collect();
        let found = found.into_iter().chain(s.earlier.values().map(|b| Secret32::from_bytes(*b)));
        found.map(|s| ActorSecret::from_seed(&s)).collect::<Vec<_>>().into_iter().fold(false, |any, s| self.actor(s) | any)
    }
    /// What `f` gives of the first key it opens by.
    fn try_all<T>(&self, f: impl Fn(&Secret32) -> Option<T>) -> Option<T> {
        self.keys.iter().find_map(|k| f(&Secret32::from_bytes(*k)))
    }
}

impl Ear {
    pub fn did(&mut self, by: usize, a: Act) {
        self.acts.push((a, [by].into()));
    }

    /// Node `i` hears all that nodes `from` have.
    pub fn heard(&mut self, i: usize, from: &BTreeSet<usize>) {
        self.acts.iter_mut().filter(|a| !a.1.is_disjoint(from)).for_each(|a| _ = a.1.insert(i));
    }

    pub fn has(&self, c: &CommitId) -> bool {
        self.commits.contains_key(c)
    }

    pub fn made(&mut self, by: usize, b: CommitBlob) {
        self.commits.entry(b.id()).or_insert((b, by, self.acts.len()));
    }

    pub fn hears(&mut self, id: BlobId, wrap: &Wrap, bytes: &[u8]) {
        self.blobs.entry(id).or_insert_with(|| (wrap.clone(), bytes.to_vec()));
    }

    /// What whoever has `first` alone opens.
    fn reach(&self, first: ActorSecret) -> Reach {
        self.reach_of([first])
    }

    /// The same of several that share all they have.
    fn reach_of(&self, first: impl IntoIterator<Item = ActorSecret>) -> Reach {
        let mut r = Reach::default();
        first.into_iter().for_each(|s| _ = r.actor(s));
        let things: Vec<Tid> = self.acts.iter().filter_map(|a| if let Act::Thing(t, _) = a.0 { Some(t) } else { None }).collect();
        let parts: Vec<(Tid, String, Value)> = self.commits.values().flat_map(|(b, ..)| b.parts.iter().filter_map(|p| {
            let a = b.header.aspects.get(p.ai).filter(|a| ct::is_role_aspect(a.ak.as_str()))?;
            Some((a.tid, a.ak.as_str().to_string(), super::read(b, p.ai)?))
        })).collect();
        let sealed_to: BTreeMap<ct::SealId, BTreeSet<ActorKeyId>> = parts.iter().filter(|p| p.1 == "keys.0").filter_map(|p| ct::KEYS.decode(&p.2).ok()).flat_map(|k| k.sealed_to).collect();
        loop {
            let mut any = false;
            for t in &things {
                let derived: Vec<ReadKey> = r.actors.values().map(|s| s.derive(t)).collect();
                derived.iter().for_each(|k| any |= r.read_key(k));
            }
            for (t, ak, v) in &parts {
                match ak.as_str() {
                    "secrets.0" => {
                        let Ok(s) = ct::SECRETS.decode(v) else { continue };
                        for (id, x) in &s.seals {
                            let k = if id.actor.0.is_public() { osis_crypto::open_public_seal(x).ok() } else { sealed_to.get(id).and_then(|to| r.seal(t, &id.key.0, &id.actor.0, to, x)) };
                            k.into_iter().for_each(|k| any |= r.read_key(&ReadKey::new(k)));
                        }
                        for (at, h) in &s.history {
                            let n = h.sealed.len().saturating_sub(osis_crypto::aead::TAG_LEN) / 64;
                            let found = r.try_all(|k| osis_crypto::open_history(t, at, k, &h.nonce, n, &h.sealed).ok());
                            // (each as if a read key: one of roles alone gives nothing the more by it)
                            found.into_iter().flatten().for_each(|(_, k)| any |= r.read_key(&ReadKey::new(k)));
                        }
                    }
                    "seeds.0" => {
                        for (id, x) in ct::Hidden::from_value(v).into_iter().flatten() {
                            let s = r.try_all(|k| osis_crypto::open_hidden(t, ak, &id, k, &x).ok()).and_then(|b| ct::Seeds::from_value(&Value::from_bytes(&b)?).ok());
                            s.iter().for_each(|s| any |= r.seeds(s));
                        }
                    }
                    "succession.0" => {
                        let told = ct::Succession::from_value(v).ok().and_then(|s| s.told);
                        let s = told.and_then(|x| r.try_all(|k| osis_crypto::open_told(t, k, &x).ok())).and_then(|b| ct::SuccessionTold::from_value(&Value::from_bytes(&b)?).ok());
                        s.iter().for_each(|s| any |= r.seeds(&s.seeds));
                    }
                    _ => {}
                }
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

    /// Whether `who` reads `t`, itself or as an actor of what it reads, after those of the first `upto` acts that `heard` has.
    fn reads(&self, who: &Tid, t: &Tid, upto: usize, heard: Option<usize>) -> bool {
        let mut roles: BTreeMap<Tid, BTreeMap<Tid, Role>> = BTreeMap::new();
        let mut of: BTreeMap<Tid, BTreeSet<Tid>> = BTreeMap::new();
        for (a, _) in self.acts.iter().take(upto).filter(|a| heard.is_none_or(|n| a.1.contains(&n))) {
            match a {
                Act::Thing(t, admin) => drop(roles.entry(*t).or_default().insert(*admin, Role::Admin)),
                Act::Actor(f, a) => drop(of.entry(*a).or_default().insert(*f)),
                Act::Role(t, a, Some(r)) => drop(roles.entry(*t).or_default().insert(*a, *r)),
                Act::Role(t, a, None) => drop(roles.entry(*t).or_default().remove(a)),
            }
        }
        let mut is = BTreeSet::from([*who]);
        loop {
            let more: BTreeSet<Tid> = roles.iter().filter(|(_, r)| r.iter().any(|(a, r)| *r >= Role::Read && is.contains(a))).flat_map(|(t, _)| of.get(t).into_iter().flatten().copied().chain([*t])).collect();
            if more.is_subset(&is) {
                return is.contains(t);
            }
            is.extend(more);
        }
    }

    /// The content commits that the node of root `root`, whose key is `first`, opens and never had a role to read, each as
    /// (writer, thing).
    pub fn wrong(&self, root: &Tid, first: &ActorSecret) -> Vec<(CommitId, usize, Tid)> {
        let opens = self.reach(first.clone()).opens;
        opens.iter().filter_map(|c| {
            let (b, by, at) = self.commits.get(c)?;
            let on: BTreeSet<Tid> = b.header.aspects.iter().filter(|a| !ct::is_role_aspect(a.ak.as_str()) && a.ak.as_str() != "created.0").map(|a| a.tid).collect();
            let may = |t: &Tid| self.reads(root, t, *at, Some(*by)) || (*at..=self.acts.len()).any(|n| self.reads(root, t, n, None));
            on.into_iter().find(|t| !may(t) && self.acts.iter().any(|a| matches!(a.0, Act::Thing(x, _) if x == *t))).map(|t| (*c, *by, t))
        }).collect()
    }

    /// Whether those who have `first`, sharing all they have, open content commit `c`.
    pub fn open_together(&self, first: impl IntoIterator<Item = ActorSecret>, c: &CommitId) -> bool {
        self.reach_of(first).opens.contains(c)
    }

    /// Every key pair of an actor that whoever has `first` comes to: what it can sign with, whatever its node would.
    pub fn secrets(&self, first: &ActorSecret) -> Vec<ActorSecret> {
        self.reach(first.clone()).actors.into_values().collect()
    }

    /// Whether whoever has `first` opens content commit `c`.
    pub fn opens(&self, first: &ActorSecret, c: &CommitId) -> bool {
        self.reach(first.clone()).opens.contains(c)
    }
}
