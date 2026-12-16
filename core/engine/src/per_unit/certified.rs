//! The certificates of the units this node opens (`Engine::sync_certificates`), indexed per
//! (commit, unit) (`Certified`): a unit's bodies of a commit read that pair's row, the record
//! module one unit's records.
//!
//! Each opened unit's certificates are followed by what deriving them read (`memo::Effects`: the
//! kept evidence derivation's rows, `per_unit::evidence::kept`, and the engine's indexes), so a follow
//! derives those of the units whose inputs moved since the last and writes the rows that
//! changed. It returns at once at its fixed point (`memo::Quiet`).

use crate::Engine;
use crate::error::Result;
use crate::per_unit::evidence::held::Ev;
use crate::per_unit::{Certs, Parts};
use crate::sync::Unit;
use osis_base::memo::{Effects, Feed, Quiet, Stamped, StampedSet, Unrecorded};
use osis_base::{CommitId, Tid};
use std::collections::BTreeSet;
use std::sync::Arc;

/// What one unit's certificates name of a commit: parts to carry, those of them a node keeping
/// the unit's thing unread reads (`Certs::walk`; `walked`: the walk names the commit, its header at
/// least), whether its header goes alone (`Certs::headers`), and the things it is a held minting
/// of whose records go (`Certs::mintings`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Named {
    pub parts: Parts,
    pub walk: Parts,
    pub walked: bool,
    pub header: bool,
    pub mints: BTreeSet<Tid>,
}

impl Named {
    fn of(certs: &Certs, c: &CommitId) -> Option<Named> {
        let parts = certs.commits.get(c).cloned().unwrap_or_default();
        let walked = certs.walk.commits.contains_key(c);
        let walk = certs.walk.commits.get(c).map(|w| w.intersection(&parts).copied().collect()).unwrap_or_default();
        let header = certs.headers.contains(c);
        let mints = certs.mintings.get(c).cloned().unwrap_or_default();
        (header || !parts.is_empty() || !mints.is_empty()).then_some(Named { parts, walk, walked, header, mints })
    }
}

/// The commits `certs` names anything of.
fn named(certs: &Certs) -> BTreeSet<CommitId> {
    certs.commits.keys().chain(&certs.headers).chain(certs.mintings.keys()).copied().collect()
}

/// Each opened unit's certificates as last derived (`None`: opened no more), followed by what
/// deriving them read.
#[derive(Clone)]
struct Follow {
    certs: Effects<Unit, Option<Arc<Certs>>>,
    /// The units opened from the first follow on (`SyncRows::read`'s feed).
    read: Option<Feed<Unit>>,
    /// Follows that derived anything, for the debug comparison's schedule.
    #[cfg(debug_assertions)]
    follows: u64,
}

impl Default for Follow {
    fn default() -> Self {
        Follow {
            certs: Effects::new("certified: certificates"),
            read: None,
            #[cfg(debug_assertions)]
            follows: 0,
        }
    }
}

/// The certificates of the units this node opens, indexed by commit and by unit.
#[derive(Clone, Default)]
pub(crate) struct Certified {
    /// The follow's fixed point.
    quiet: Quiet,
    follow: Follow,
    /// Units whose certificates were derived so far: what a count test reads.
    pub(crate) derived: u64,
    /// The opened units.
    pub(crate) read: StampedSet<Unit>,
    /// Per (commit, opened unit) whose certificates name it, what they name; a pair coming to
    /// be named goes to the feed (`Engine::certified_feed`).
    of: Stamped<(CommitId, Unit), Named>,
    /// Per opened unit, the records its certificates name.
    records: Stamped<Unit, Arc<BTreeSet<Tid>>>,
    /// Per record, the opened units whose certificates name it (`records` the other way).
    pub(crate) namers: Stamped<Tid, Arc<BTreeSet<Unit>>>,
    /// Per opened unit, the records its thing's role entries' evidence names
    /// (`Certs::role_records`).
    pub(crate) role_records: Stamped<Unit, Arc<BTreeSet<Tid>>>,
    /// Per opened thing unit, what a node keeping its thing in a blind store reads of its certificates
    /// (`Certs::walk`).
    pub(crate) walk: Stamped<Unit, Arc<crate::per_unit::Walk>>,
}

/// Adds `t` to the set at `k` (`add`) or takes it out, an emptied set leaving; a key new to the
/// map goes to its feed.
fn member<K: Ord + Clone + std::hash::Hash + Send + Sync + 'static>(m: &mut Stamped<K, Arc<BTreeSet<Unit>>>, k: &K, t: &Unit, add: bool) {
    let f = |v: Option<Arc<BTreeSet<Unit>>>| {
        let mut v = v.unwrap_or_default();
        let s = Arc::make_mut(&mut v);
        if add {
            s.insert(*t);
        } else {
            s.remove(t);
        }
        (!v.is_empty()).then_some(v)
    };
    m.update_fed(k.clone(), f)
}

impl Certified {
    /// Opened unit `g`'s certificates moved from `was` to `now` (`None`: not opened): its rows
    /// written where they differ.
    fn put(&mut self, g: &Unit, was: Option<&Certs>, now: Option<&Certs>) {
        match now {
            Some(_) => self.read.insert(*g),
            None => self.read.remove(g),
        };
        let none = Certs::default();
        let (was, now) = (was.unwrap_or(&none), now.unwrap_or(&none));
        // per (commit, thing), and per commit
        let ids: BTreeSet<CommitId> = named(was).union(&named(now)).copied().collect();
        osis_base::costs::count("certified: commits compared", ids.len() as u64);
        for id in &ids {
            let (a, b) = (Named::of(was, id), Named::of(now, id));
            if a == b {
                continue;
            }
            self.of.update_fed((*id, *g), |_| b);
        }
        // its records, and per record its namers
        if was.records != now.records {
            let v = (!now.records.is_empty()).then(|| Arc::new(now.records.clone()));
            self.records.update(*g, |_| v);
        }
        if was.role_records != now.role_records {
            let v = (!now.role_records.is_empty()).then(|| Arc::new(now.role_records.clone()));
            self.role_records.update(*g, |_| v);
        }
        for r in was.records.difference(&now.records) {
            member(&mut self.namers, r, g, false);
        }
        for r in now.records.difference(&was.records) {
            member(&mut self.namers, r, g, true);
        }
        if was.walk != now.walk {
            let v = (now.walk != Default::default()).then(|| Arc::new(now.walk.clone()));
            self.walk.update(*g, |_| v);
        }
    }
}

impl Engine {
    /// The units whose certificates `Certified` keeps: the opened ones (`SyncRows::read`),
    /// whole: for tests.
    #[cfg(test)]
    pub(crate) fn read_units(&mut self) -> Result<Arc<BTreeSet<Unit>>> {
        self.follow_rows()?;
        Ok(Arc::new((*self.core.closure.sync_rows().read).clone()))
    }

    /// Brings `Certified` up to date. Read by no caller: what a caller reads is the rows
    /// (`certified`, `certified_records`). Whether a row moved.
    pub(crate) fn follow_certificates(&mut self) -> Result<bool> {
        // a writer step, judged at now
        if !osis_base::memo::computing() {
            self.step_to_now();
        }
        if self.certificates_quiet()? {
            return Ok(false);
        }
        osis_base::costs::count("certified: follows", u64::from(!self.certificates_settled(Quiet::holds_here)));
        let _u = Unrecorded::start();
        let from = Quiet::begin();
        let r = self.follow_due();
        let mut quiet = self.core.units.certified.quiet;
        quiet.ended(from, r.is_ok());
        self.core.units.certified.quiet = quiet;
        r
    }

    /// Whether `follow_certificates` would do nothing: the sync set's rows are at their fixed
    /// point (the follow runs theirs) and so is it (`Quiet`).
    pub(crate) fn certificates_quiet(&mut self) -> Result<bool> {
        self.follow_rows()?;
        Ok(self.certificates_settled(Quiet::holds))
    }

    /// `certificates_quiet` after the rows' follow, by `at` (`Quiet::holds`, or `holds_here` to
    /// count a follow).
    fn certificates_settled(&self, at: fn(&Quiet, bool) -> bool) -> bool {
        let c = &self.core.units.certified;
        at(&c.quiet, c.follow.certs.idle())
    }

    /// The certificates of each opened unit whose inputs moved since the last follow derived
    /// anew, the rows written where they moved. Whether any did.
    fn follow_due(&mut self) -> Result<bool> {
        self.follow_rows()?;
        let ev = self.kept_evidence()?;
        let mut f = std::mem::take(&mut self.core.units.certified.follow);
        let r = self.follow_due_in(&ev, &mut f);
        self.core.units.certified.follow = f;
        r
    }

    /// `follow_due` on `f`, taken out of `Certified`: a failed derivation leaves its unit due
    /// (`Effects::try_settle`).
    fn follow_due_in(&mut self, ev: &Ev, f: &mut Follow) -> Result<bool> {
        let came: Vec<Unit> = match f.read.as_mut() {
            Some(feed) => feed.added(),
            None => {
                f.read = Some(self.core.closure.sync_rows().read.feed());
                self.core.closure.sync_rows().read.iter().copied().collect()
            }
        };
        for g in came {
            f.certs.want(g);
        }
        let mut moved = false;
        let due = f.certs.due();
        #[cfg(debug_assertions)]
        let compare = !due.is_empty() && {
            f.follows += 1;
            f.follows.is_power_of_two()
        };
        for g in due {
            if !f.certs.checking(&g) {
                self.core.units.certified.derived += 1;
            }
            let Some((was, now)) = f.certs.try_settle(&g, || self.certificates_read(ev, &g))? else { continue };
            self.core.units.certified.put(&g, was.flatten().as_deref(), now.as_deref());
            moved = true;
            if now.is_none() {
                f.certs.unwant(&g);
            }
        }
        #[cfg(debug_assertions)]
        if compare {
            let differs = osis_base::costs::paused(|| self.certified_differs(ev, f))?;
            debug_assert_eq!(differs, None, "the followed certificates differ from those derived anew");
        }
        Ok(moved)
    }

    /// `g`'s certificates while it is opened.
    fn certificates_read(&mut self, ev: &Ev, g: &Unit) -> Result<Option<Arc<Certs>>> {
        if !self.core.closure.sync_rows().read.contains(g) {
            return Ok(None);
        }
        Ok(Some(Arc::new(self.sync_certificates(ev, g)?)))
    }

    /// The first difference between what `f` and the rows keep and every opened unit's
    /// certificates derived anew (tests, debug builds).
    fn certified_differs(&mut self, ev: &Ev, f: &Follow) -> Result<Option<String>> {
        let read: Vec<Unit> = self.core.closure.sync_rows().read.iter().copied().collect();
        let mut anew = Certified::default();
        for g in &read {
            let now = self.sync_certificates(ev, g)?;
            if f.certs.current(g).flatten().as_deref() != Some(&now) {
                return Ok(Some(format!("unit {g:?}: followed {:?}, derived anew {now:?}", f.certs.current(g))));
            }
            anew.put(g, None, Some(&now));
        }
        let c = &self.core.units.certified;
        if !c.read.iter().eq(read.iter()) {
            return Ok(Some(format!("the rows' read things {:?}, read {read:?}", c.read.iter().collect::<Vec<_>>())));
        }
        Ok((!c.of.iter().eq(anew.of.iter()) || !c.records.iter().eq(anew.records.iter()) || !c.namers.iter().eq(anew.namers.iter()) || !c.role_records.iter().eq(anew.role_records.iter()) || !c.walk.iter().eq(anew.walk.iter())).then(|| "a certificate row is not the one written from nothing".to_string()))
    }

    /// `certified_differs` of the state as followed (tests: `check_evidence`).
    pub(crate) fn check_certified(&mut self) -> Result<Option<String>> {
        self.follow_certificates()?;
        let ev = self.kept_evidence()?;
        let f = std::mem::take(&mut self.core.units.certified.follow);
        let out = osis_base::costs::paused(|| self.certified_differs(&ev, &f));
        self.core.units.certified.follow = f;
        out
    }

    /// The opened units whose certificates name commit `c` (spec/sync-judgement.md §2 Evidence
    /// of a unit), as they stand: recorded by no memo, as the set grows with every unit naming
    /// `c`. What follows it reads the pairs added since (`certified_feed`).
    pub fn certified_units(&mut self, c: &CommitId) -> Result<Vec<Unit>> {
        self.follow_certificates()?;
        let _u = Unrecorded::start();
        let from = (*c, Unit::thing(Tid::from_bytes([0; 15])));
        Ok(self.core.units.certified.of.range(from..).take_while(|(k, _)| k.0 == *c).map(|(k, _)| k.1).collect())
    }

    /// A cursor over the (commit, opened unit) pairs whose certificates come to name the commit
    /// from now on (`certified_added`).
    pub fn certified_feed(&mut self) -> Result<osis_base::memo::Feed<(CommitId, Unit)>> {
        self.follow_certificates()?;
        Ok(self.core.units.certified.of.feed())
    }

    /// The pairs `f` (`certified_feed`) came to cover since its last read.
    pub fn certified_added(&mut self, f: &mut osis_base::memo::Feed<(CommitId, Unit)>) -> Result<Vec<(CommitId, Unit)>> {
        self.follow_certificates()?;
        Ok(f.added())
    }

    /// What opened unit `s`'s certificates name of commit `c`: a read of that pair alone.
    pub(crate) fn certified_of(&mut self, c: &CommitId, s: &Unit) -> Result<Option<Named>> {
        self.follow_certificates()?;
        Ok(self.core.units.certified.of.get(&(*c, *s)).cloned())
    }

    /// The records opened unit `t`'s certificates name (`Certs::records`), a read of `t`'s entry
    /// alone: for tests (`Certified::namers` is what the follows read).
    #[cfg(test)]
    pub(crate) fn certified_records(&mut self, t: &Unit) -> Result<Arc<BTreeSet<Tid>>> {
        self.follow_certificates()?;
        Ok(self.core.units.certified.records.get(t).cloned().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::Engine;
    use crate::Mutation;
    use crate::local_peer::LocalPeer;
    use osis_base::{Ak, Role, Value, Time};
    use osis_schema::core_types as ct;

    /// The rows `follow_cert_records` keeps equal those derived whole from the certificates.
    fn check(e: &mut Engine, step: &str) {
        e.follow_certificates().unwrap();
        let things = e.read_units().unwrap();
        e.follow_cert_records().unwrap();
        assert!(e.core.units.cert_records.rows.keys().all(|t| things.contains(t)), "{step}: a certificate record row of a unit not opened");
        for t in things.iter() {
            let got = e.core.units.cert_records.rows.get(t).map(|x| (**x).clone()).unwrap_or_default();
            assert_eq!(got, e.cert_records_whole(t).unwrap(), "{step}: certificate records of {t:?}");
        }
    }

    // spec/sync-judgement.md §2 Evidence of a unit: a thing granted across three accounts and
    // written by each; at every step every node's list and record rows equal their derivation
    // whole, and a reader holds what its write rests on.
    #[test]
    fn rows_follow_the_certificates() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let (b, c) = (lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let ak = Ak::new("x:a.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        m.set(t, &ak, &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.hold(t);
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &grant(Role::Write)).unwrap();
        lp.peers[0].engine.grant(&t, &c, &grant(Role::Read)).unwrap();
        lp.sync_all().unwrap();
        for p in &mut lp.peers {
            check(&mut p.engine, "granted");
        }
        let mut m = Mutation::new();
        m.set(t, &ak, &Value::Int(2)).unwrap();
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        for p in &mut lp.peers {
            check(&mut p.engine, "written");
        }
        assert_eq!(lp.peers[2].engine.get(&t, &ak).unwrap(), Some(Value::Int(2)), "the reader holds the writer's write");
    }

    // Certificates derived on a closed node fail: a read the store refuses is never an answer
    // (failed: the holders' current key commits read as none, so certificates derived anew
    // there differed from those followed).
    #[test]
    fn certificates_derived_on_a_closed_node_fail() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let b = lp.peers[1].engine.tid();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        m.set(t, &Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.hold(t);
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &read).unwrap();
        lp.sync_all().unwrap();
        let e = &mut lp.peers[0].engine;
        e.follow_certificates().unwrap();
        e.close();
        assert!(e.certificates(&crate::sync::Unit::thing(t)).is_err(), "certificates derived on a closed node");
    }

    // The wall clock goes back with nothing read since. A follow
    // judges at now, so no read inside it moves the memo clock and leaves the certificates
    // derived before it stale (failed: judged at the clock as last set, the first read of a
    // derivation set it back and the certificates followed differed from those derived anew).
    #[test]
    fn a_follow_judges_at_the_wall_clock_moved_back() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let b = lp.peers[1].engine.tid();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        m.set(t, &Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.hold(t);
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        for p in &mut lp.peers {
            assert_eq!(p.engine.check_certified().unwrap(), None);
            p.clock.set(Time(1_700_000_000_000 - 21));
            assert_eq!(p.engine.check_certified().unwrap(), None, "followed at the clock moved back");
        }
    }
}
