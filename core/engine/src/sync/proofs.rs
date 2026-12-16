//! Connection proofs (spec/sync-opens.md §2): what this node proves (`Engine::proving`), how a
//! peer's proofs are judged (`Engine::proven`), and what the proven roles decide: who a
//! peer may be (spec/sync-set.md §3 To be waited for), whom a Stranded message goes to
//! (spec/sync-status.md §4 Stranded), and whether some other node may hold a unit
//! (spec/sync-status.md §3).
//!
//! Who writes each input a verifier reads, and why it cannot lift a peer above what this node's
//! reading gives:
//! - the proof's signature: the peer, by a key; the key hop is judged here (the record's key, or a
//!   key grant this node's reading applies), never on the peer's word;
//! - the claimed path: the peer; each hop is a grant this node's reading (with the copies, below)
//!   applies, and a path proves at most the least of its hops;
//! - the copies: the peer chooses them (a removed node with old keys picks the commits that undo
//!   its removal; each side of a permanent fork picks its own side). They are taken in only as a
//!   trial (`Engine::trial`): verified and applied as any receipt, the sides that receipt records
//!   recorded (Held first), and all of it undone after. Invariant (the guard): a proof judged on
//!   a reading that undoes a lowering this node's own reading applies proves nothing, so no copy
//!   brings back a removed or lowered node, and no copy moves this node to another side of a
//!   fork. A node lowered concurrently proves at the role its path gives here.
//! - the role on S: this node's reading alone (no copy reaches it): a proven thing is trusted at
//!   most at the role its path gives (the proven role), never at the claimed thing's role alone.

use crate::sync::Unit;
use crate::Engine;
use crate::engine::Core;
use crate::error::Result;
use osis_base::{Holder, Role, SignKey, Tid};
use osis_blob::Certificates;
use osis_commit::CommitBlob;
use osis_crypto::SigningSecret;
use osis_perm::{At, WriteId};
pub use osis_store::Claim;
use std::collections::BTreeSet;
use std::sync::Arc;

/// One proof this node makes: a key holding a grant on `record`'s thing, and the path claimed.
#[derive(Clone)]
pub struct Prover {
    pub key: SigningSecret,
    pub record: osis_base::CreationRecord,
    pub path: Vec<Tid>,
}

impl Prover {
    /// The claim this proof makes.
    pub fn claim(&self) -> Claim {
        Claim { thing: self.record.tid(), key: self.key.verifying_key().to_bytes(), path: self.path.clone() }
    }
}

/// What this node proves on a connection (spec/sync-opens.md §2): its proofs in proof order,
/// and the copies backing them.
#[derive(Clone, Default)]
pub struct Proving {
    pub provers: Vec<Prover>,
    pub copies: Certificates,
}

/// A thing a peer's proof proved, with the role its path gives it here now (`None`: the path
/// once gave it a role and gives none now; a thing whose path never gave one is not listed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProvenThing {
    pub thing: Tid,
    pub role: Option<Role>,
}

/// A lowering this node's own reading applies: its write, its grant and the role it set.
type Lowering = (WriteId, Tid, Tid, Option<Role>);

impl Core {
    /// The things `c` proves on this node's reading at `now` (wall ms): the signed thing while
    /// the key hop gives a role, then each thing of the path while every hop up to it does
    /// (spec/sync-opens.md §2), each at the least of its hops so far. The signed thing first;
    /// the list stops at the first thing no hop up to ever gave a role. With the earliest
    /// `until` after `now` of a hop it read alive: the answer holds until then.
    fn claimed(&self, c: &Claim, now: u64) -> (Vec<ProvenThing>, Option<u64>) {
        let ts = crate::flows::ts_at(now);
        let tl = self.timelines();
        let key = SignKey(c.key);
        let mut until: Option<u64> = None;
        let mut alive = |e: &osis_perm::Grant| {
            if let Some(u) = e.until {
                until = Some(until.map_or(u.0, |x| x.min(u.0)));
            }
            e.role
        };
        let hop = tl.key_grant(&key, &c.thing).filter(|e| e.alive_at(Some(ts))).map(|e| alive(&e));
        if hop.is_none() && !tl.key_grants(&c.thing, None).contains_key(&key) {
            return (Vec::new(), until);
        }
        let mut out = vec![ProvenThing { thing: c.thing, role: hop }];
        let (mut role, mut prev) = (hop, c.thing);
        for x in &c.path {
            let grant = tl.on(x).and_then(|o| o.roster(At::now(ts)).get(&prev).map(&mut alive));
            if grant.is_none() && !tl.get(&prev).is_some_and(|t| t.roles_ever(&prev).contains_key(x)) {
                break;
            }
            role = role.min(grant);
            out.push(ProvenThing { thing: *x, role });
            prev = *x;
        }
        (out, until)
    }

    /// The lowerings this node's reading applies (spec/validity.md §1.1): grant writes on a
    /// thing's grant giving below admin at their `ts`.
    fn applied_lowerings(&self) -> Vec<Lowering> {
        let tl = self.timelines();
        let mut out = Vec::new();
        for w in tl.applied_writes().into_keys() {
            let Some(rc) = tl.role_commit(&w.0) else { continue };
            let Some(op) = rc.ops.get(w.1 as usize) else { continue };
            let Holder::Thing(h) = op.holder else { continue };
            let set = op.grant.filter(|e| e.alive_at(Some(rc.ts))).map(|e| e.role);
            if set < Some(Role::Admin) {
                out.push((w, h, op.target, set));
            }
        }
        out
    }

    /// Whether this node's reading undoes one of `own`: it does not apply it, and its grant gives
    /// more than it set.
    fn undoes(&self, own: &[Lowering]) -> bool {
        let tl = self.timelines();
        let grants = tl.edges_at(None);
        own.iter().any(|(w, h, t, set)| !tl.is_applied(w) && grants.get(h, t).map(|e| e.role) > *set)
    }

    /// Whether `t` is held only by this node: an own thing, or a thing without a key of its own
    /// whose holders are all held only by this node (spec/sync-status.md §3 held by no other node).
    fn held_here_only(&self, t: &Tid, seen: &mut BTreeSet<Tid>) -> bool {
        if self.is_own(t) {
            return true;
        }
        if !seen.insert(*t) || self.created(t).is_some_and(|r| r.key().is_some()) {
            return false;
        }
        let holders = self.key_holders(t);
        !holders.is_empty() && holders.iter().all(|(m, _)| self.held_here_only(m, seen))
    }
}

impl Engine {
    /// What this node proves on a connection, in proof order (spec/sync-opens.md §2): its node
    /// thing claiming each thing it holds a grant on (its accounts), or nothing past itself where
    /// it holds none, then its held link keys by ascending tid; and as copies the grant writes on
    /// those claimed grants, with their evidence and records.
    pub fn proving(&mut self) -> Result<Proving> {
        let me = self.core.tid();
        let targets: BTreeSet<Tid> = self.core.timelines().edges_at(None).targets(&me).copied().collect();
        let node = |path: Vec<Tid>| Prover { key: self.core.id.signing().clone(), record: self.core.id.record().clone(), path };
        let mut provers: Vec<Prover> = if targets.is_empty() { vec![node(Vec::new())] } else { targets.iter().map(|t| node(vec![*t])).collect() };
        provers.extend(self.core.link_keys.values().map(|k| Prover { key: k.signing().clone(), record: k.record().clone(), path: Vec::new() }));
        let copies = self.path_copies(&me, &targets)?;
        Ok(Proving { provers, copies })
    }

    /// Certificate copies of the grant writes on `holder`'s grants on `targets`, with their
    /// evidence and records (`copies_of`).
    fn path_copies(&mut self, holder: &Tid, targets: &BTreeSet<Tid>) -> Result<Certificates> {
        let mut seeds = Vec::new();
        for t in targets {
            if let Some(o) = self.core.timelines().on(t) {
                seeds.extend(o.held().filter(|(_, _, op)| op.holder == Holder::Thing(*holder)).map(|(w, _, _)| (w.0, *t)));
            }
        }
        self.copies_of(&seeds, &[*holder])
    }

    /// Certificate copies of held commits' `roles.0` parts on the things paired with them, with
    /// their evidence, and the records of those things, of `also` and of the evidence
    /// (spec/wire.md §11.2 Prove's copies).
    pub fn copies_of(&mut self, writes: &[(osis_base::CommitId, Tid)], also: &[Tid]) -> Result<Certificates> {
        let ev = self.evidence_now()?;
        let mut certs = crate::per_unit::Certs::default();
        for (c, t) in writes {
            certs.records.insert(*t);
            let Some(h) = self.header(c) else { continue };
            let Some(ai) = h.aspect_index(t, "roles.0") else { continue };
            certs.commits.entry(*c).or_default().insert(ai);
            certs.records.insert(h.author);
            self.add_closure(&ev, &BTreeSet::from([(*c, *t)]), &mut certs);
        }
        certs.records.extend(also.iter().copied());
        self.close_records(&ev, &mut certs);
        let (commits, records) = self.certs_values(&certs)?;
        Ok(Certificates { commits, records })
    }

    /// The things a peer's proofs prove here now (spec/sync-opens.md §2), each claim's in order:
    /// judged on what this node holds with `copies` taken in as a trial, the sides their receipt
    /// records, for this judgement alone; nothing where that reading undoes a lowering this
    /// node's own reading applies (the guard). With no copy this node lacks, its own reading. A
    /// memo per (claims, copies): it moves with what it read.
    pub fn proven(&mut self, claims: &[Claim], copies: &Certificates) -> Result<Arc<Vec<ProvenThing>>> {
        let mut h = osis_base::hash::Hasher::new();
        for c in claims {
            h.update(c.thing.as_bytes()).update(&c.key).update(&(c.path.len() as u64).to_be_bytes());
            for t in &c.path {
                h.update(t.as_bytes());
            }
        }
        let mut bytes = Vec::new();
        for v in &copies.commits {
            osis_base::cbor::encode_into(v, &mut bytes);
        }
        for r in &copies.records {
            osis_base::cbor::encode_into(&r.to_value(), &mut bytes);
        }
        let k = h.update(&bytes).finalize();
        osis_base::memo::Memo::get_in(self, |e| &e.core.facade.proven, &k, |e| e.proven_now(claims, copies).map(Arc::new))
    }

    fn proven_now(&mut self, claims: &[Claim], copies: &Certificates) -> Result<Vec<ProvenThing>> {
        let blobs: Vec<CommitBlob> = copies.commits.iter().filter_map(|v| CommitBlob::decode(&osis_base::encode(v)).ok()).filter(|b| !self.core.ix.commits.contains_key(&b.id())).collect();
        let records: Vec<osis_base::CreationRecord> = copies.records.iter().filter(|r| self.core.created(&r.tid()).is_none()).cloned().collect();
        // each claim at the time, holding until the first `until` a hop read alive passes
        let judge = |core: &Core, now: u64| {
            let mut until: Option<u64> = None;
            let mut out = Vec::new();
            for c in claims {
                let (p, u) = core.claimed(c, now);
                out.extend(p);
                until = match (until, u) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            }
            (out, until)
        };
        if blobs.is_empty() && records.is_empty() {
            return Ok(self.core.time.at(|now| judge(&self.core, now)));
        }
        // judged at the clock, holding until the first `until` a hop read alive passes; what the
        // trial itself reads of the clock (a copy's arrival) it reads as any reader does
        let now = self.core.time.until(None);
        let own = self.core.applied_lowerings();
        let (out, until) = self.trial(records, blobs, |core| if core.undoes(&own) { (Vec::new(), None) } else { judge(core, now) })?;
        self.core.time.until(until);
        Ok(out)
    }

    /// The proven thing among `proven` whose proven role on read unit `s`'s thing is read or
    /// above (spec/sync-status.md §4 Stranded: whom a Stranded message goes to, any node that may
    /// re-seal the holder, spec/keys.md §14 Re-seal).
    pub fn resealer_of(&mut self, s: &Unit, proven: &[ProvenThing]) -> Result<Option<Tid>> {
        if self.read_head(s)?.is_none() {
            return Ok(None);
        }
        let a = s.tid;
        for p in proven {
            if self.proven_role(p, &a)? >= Some(Role::Read) {
                return Ok(Some(p.thing));
            }
        }
        Ok(None)
    }

    /// Whether a peer whose proofs prove `proven` is answered Head of `s` where S is not open on
    /// its connection, and told HeadMoved (spec/sync-opens.md §4 What a request is answered): S
    /// synced here and a proven thing, or the public (its own grant, or through holders: anyone
    /// may act for it), holding a role on S's thing by its readings (`Engine::view_role`), read
    /// or kept in a blind store alike. Who writes each input: the proofs, the peer, judged as `proven`
    /// says; the roles, S's admins, by the role commits this node holds.
    pub fn answers_head(&mut self, s: &Unit, proven: &[ProvenThing]) -> Result<bool> {
        self.follow_read_things()?;
        if self.synced_holding(s)?.is_none() {
            return Ok(false);
        }
        let a = s.tid;
        if self.view_role(&a, &Tid::PUBLIC)?.is_some() {
            return Ok(true);
        }
        self.proves_role(&a, proven)
    }

    /// The role proven thing `p` is trusted at on `a` (spec/sync-opens.md §2 proven role): the
    /// least of what its path gives and its own role on `a` here, by `a`'s readings
    /// (`Engine::view_role`: a thing kept in a blind store under a fork, on some side). The
    /// public's grant proves nothing of the peer: where it reads `a`, any party may hold it.
    fn proven_role(&mut self, p: &ProvenThing, a: &Tid) -> Result<Option<Role>> {
        let on = if p.thing == *a { Some(Role::Admin) } else { self.view_role(a, &p.thing)? };
        Ok(p.role.min(on))
    }

    /// Whether a thing among `proven` holds a role on `a` (`proven_role`).
    fn proves_role(&mut self, a: &Tid, proven: &[ProvenThing]) -> Result<bool> {
        for p in proven {
            if self.proven_role(p, a)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether a peer whose proofs prove `proven` may hold `s` (spec/sync-set.md §3 To be waited
    /// for, who it may be): S kept in a blind store, any peer; else a proven thing other than this node's
    /// own with a proven role on S's thing.
    pub fn may_hold(&mut self, s: &Unit, proven: &[ProvenThing]) -> Result<bool> {
        self.follow_read_things()?;
        let Some(holding) = self.synced_holding(s)? else { return Ok(false) };
        if holding == super::Holding::Unread {
            return Ok(true);
        }
        let others: Vec<ProvenThing> = proven.iter().filter(|p| !self.core.is_own(&p.thing)).copied().collect();
        self.proves_role(&s.tid, &others)
    }

    /// Whether a thing a peer's proofs prove holds a role on `s`'s thing by the rosters here
    /// (spec/sync-opens.md §6 Served out: a removed holder holds none); `s` kept in a blind store, this
    /// node cannot tell: yes.
    pub fn holds_role(&mut self, s: &Unit, proven: &[ProvenThing]) -> Result<bool> {
        self.follow_read_things()?;
        let Some(holding) = self.synced_holding(s)? else { return Ok(true) };
        if holding == super::Holding::Unread {
            return Ok(true);
        }
        self.proves_role(&s.tid, proven)
    }

    /// Whether some node other than this one may read `t` by the rosters here
    /// (spec/sync-status.md §2): a holder at read or above that is not held only by this node. A
    /// holder below read holds of `t`'s thing unit its role entries alone.
    pub fn others_may_read(&self, t: &Tid) -> bool {
        self.core.key_holders(t).iter().any(|(m, r)| *r >= Role::Read && !self.core.held_here_only(m, &mut BTreeSet::new()))
    }

    /// Whether some node other than this one may hold `s` by the rosters here (spec/sync-status.md
    /// §3): S kept in a blind store, yes; read, unless no thing holds a role on its thing but this node's
    /// own things and things only they hold roles on.
    pub fn others_may_hold(&mut self, s: &Unit) -> Result<bool> {
        self.follow_read_things()?;
        let Some(holding) = self.synced_holding(s)? else { return Ok(false) };
        if holding == super::Holding::Unread {
            return Ok(true);
        }
        Ok(!self.core.held_here_only(&s.tid, &mut BTreeSet::new()))
    }
}
