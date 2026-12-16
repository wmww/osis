//! The check of principle "Removed is never held" (notes/principles.md): a node that lost a role
//! holds, opens and is served nothing a node that never had it would.

use super::World;
use osis::internals::base::BlobId;
use osis::internals::engine::sync::Unit;
use osis::{Role, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// What a node holds of a thing, as the check compares it: every part a node that never had a
/// role there would hold alike.
#[derive(Debug, PartialEq, Eq)]
pub struct Held {
    /// The sync store's entries of the thing's units (thing unit, then kept), by blob: what it
    /// holds and serves, and so every size.
    pub entries: [BTreeSet<BlobId>; 2],
    /// Of them, those its own secrets of the thing open.
    pub opened: BTreeSet<BlobId>,
    /// The thing's epochs it holds a secret of, per role, and those it holds anything opening
    /// under (a roles secret alone).
    pub secrets: BTreeMap<Role, (Vec<osis::internals::crypto::Epoch>, Vec<osis::internals::crypto::Epoch>)>,
    /// The commits its engine holds with a part on the thing.
    pub commits: BTreeSet<osis::internals::RawCommitId>,
    /// Its holders as the node lists them (`holders`), each holder named with its role.
    pub holders: Vec<(Tid, Role, Vec<Tid>)>,
}

impl World {
    /// What node `i` holds of `t` (`Held`): a probe of state, each thing `rename` names listed as
    /// the one it maps to (a twin's as the node's it is compared with).
    pub fn held_of(&self, i: usize, t: Tid, rename: &[(Tid, Tid)]) -> Held {
        let db = self.db(i);
        let entries = [Unit::thing(t), Unit::kept(t)].map(|u| osis::internals::held_entries(db, &u).unwrap().into_iter().map(|(b, _)| b).collect());
        let epochs = osis::internals::with_engine(db, |e| e.epochs(&t));
        let opening: Vec<osis::internals::Secret32> = epochs.as_ref().map(|e| e.opening().into_iter().map(|(_, s)| s).collect()).unwrap_or_default();
        let wraps: Vec<_> = [Unit::thing(t), Unit::kept(t)].iter().flat_map(|u| osis::internals::held_entries(db, u).unwrap()).collect();
        let opened = wraps.iter().filter(|(b, w)| osis::internals::blob::unwrap_any(&opening, b, w).is_some()).map(|(b, _)| *b).collect();
        let secrets = epochs
            .map(|e| {
                [Role::Sync, Role::Read, Role::Write, Role::Admin]
                    .iter()
                    .map(|r| {
                        let re = e.role(*r);
                        (*r, (re.held_newest_first().into_iter().map(|(x, _)| x).collect(), re.opening_newest_first().into_iter().map(|(x, _)| x).collect()))
                    })
                    .filter(|(_, (a, b)): &(Role, (Vec<_>, Vec<_>))| !a.is_empty() || !b.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let commits = osis::internals::with_engine(db, |e| e.core.st.on_thing(&t).collect());
        let name = |x: Tid| rename.iter().find(|(from, _)| *from == x).map_or(x, |(_, to)| *to);
        let mut holders: Vec<(Tid, Role, Vec<Tid>)> = db.holders(t).unwrap_or_default().into_iter().map(|h| (name(h.thing), h.role, h.through.into_iter().map(name).collect())).collect();
        holders.sort();
        Held { entries, opened, secrets, commits, holders }
    }

    /// Principle "Removed is never held": once the world is quiet, each node that lost a role on a
    /// thing (its role now below the highest it was given) and has seen that (it answers the
    /// role the log gives it) holds, opens and lists of the thing exactly what its twin does: a
    /// node joined now with the same contacts, holding the same things by its node thing's
    /// strong, and given its roles now, never more. Any difference fails, naming it. Forked things
    /// are not judged (their roles are a side's). Joins the twins and quiets the world. How many
    /// (thing, node) pairs it judged.
    pub fn removed_never_held(&mut self) -> usize {
        let role = |w: &World, t: &Tid, j: usize| w.log.roles.get(t).and_then(|r| r.get(&j)).copied();
        let mut lost: BTreeMap<usize, Vec<Tid>> = BTreeMap::new();
        for (&(t, j), &peak) in &self.log.peak {
            let now = role(self, &t, j);
            if now < Some(peak) && !self.log.forks.contains_key(&t) && self.nodes[j].db.is_some() && self.db(j).role_on(t).ok().flatten() == now {
                lost.entry(j).or_default().push(t);
            }
        }
        if lost.is_empty() {
            return 0;
        }
        let judged = lost.values().map(Vec::len).sum();
        let mut twins = Vec::new();
        for (&j, things) in &lost {
            let x = self.join(self.nodes[j].seed ^ 0x7417);
            // its clock the node's: told of skew where the node is
            self.skew(x, self.nodes[j].skew.load(std::sync::atomic::Ordering::Relaxed));
            for (a, b) in self.log.contacts.clone() {
                if b == j {
                    self.contact(a, x).unwrap();
                }
                if a == j {
                    self.contact(x, b).unwrap();
                }
            }
            let roles: Vec<(Tid, Role)> = self.log.roles.iter().filter(|(t, _)| !self.log.forks.contains_key(t)).filter_map(|(t, r)| r.get(&j).map(|r| (*t, *r))).collect();
            for (u, r) in roles {
                let admin = self.log.roles[&u].iter().find(|(i, r)| **r == Role::Admin && *i != &j && self.nodes[**i].db.is_some()).map(|(i, _)| *i);
                if let Some(a) = admin {
                    self.grant(a, u, x, r, osis::GrantOpts::default()).unwrap();
                }
            }
            twins.push((j, x, things.clone()));
        }
        // its grants reach every holder before it redeems
        self.quiet();
        for (j, x, _) in twins.clone() {
            let held: Vec<Tid> = self.log.held.iter().filter(|(_, i)| *i == j).map(|(u, _)| *u).filter(|u| !self.log.forks.contains_key(u)).collect();
            for u in held {
                // by a locator of a node holding a role there, as `j`'s was; a twin given no role
                // there (no other admin could grant it) redeems none, no holder answering it
                let given = role(self, &u, x);
                let by = self.log.roles.get(&u).into_iter().flatten().find(|(i, r)| **i != j && **i != x && Some(**r) >= given.map(|g| g.min(Role::Read)) && self.log.held.contains(&(u, **i)) && self.nodes[**i].db.is_some()).map(|(i, _)| *i);
                // one it cannot dial (or holding no role, which no holder answers) it holds by its
                // strong alone, as one written into its node thing
                if !by.filter(|_| given.is_some()).is_some_and(|i| self.hand(i, u, x).is_ok()) {
                    let me = self.party(x);
                    // a strong to a thing it holds no role on names a thing it does not hold
                    self.expect(x, move |k| matches!(k, osis::internals::core_types::NotificationKind::NotHeld(n) if n.target.0 == u));
                    crate::common::TestWrites::commit_with(self.db(x), |w| w.hold(me, u)).unwrap();
                    self.log.held.insert((u, x));
                }
            }
        }
        self.quiet();
        for (j, x, things) in twins {
            for t in things {
                let peak = self.log.peak[&(t, j)];
                let what = format!("node {j}, its role on {t} {:?} after {peak:?},", role(self, &t, j));
                self.holds_alike(j, x, t, &[], &what);
            }
        }
        judged
    }

    /// Node `j`, which lost a role on `t` (`what` says how), holds of `t` exactly what node `x`,
    /// never given it, does (`Held`), `x`'s things in `twins` read as the node's.
    pub fn holds_alike(&self, j: usize, x: usize, t: Tid, twins: &[(Tid, Tid)], what: &str) {
        // the twin and the node swap names: where the node still holds a role both are holders
        let twins: Vec<(Tid, Tid)> = twins.iter().copied().chain([(self.party(x), self.party(j)), (self.party(j), self.party(x))]).collect();
        let (mine, twin) = (self.held_of(j, t, &[]), self.held_of(x, t, &twins));
        if mine != twin {
            panic!("removed-never-held: {what} holds unlike its twin (node {x}), never given more:\n{}", self.unlike(j, x, &mine, &twin));
        }
    }

    /// What differs between `a`'s and `b`'s holding, named.
    fn unlike(&self, i: usize, x: usize, a: &Held, b: &Held) -> String {
        let mut out = Vec::new();
        // a blob named by the commit some live node knows it as
        let commit = |bl: &BlobId| {
            (0..self.nodes.len()).filter(|n| self.nodes[*n].db.is_some()).find_map(|n| {
                osis::internals::with_engine(self.db(n), |e| {
                    let c = e.blob_commit(bl)?;
                    let m = e.core.st.ix.commits.get(&c)?;
                    Some(format!("{c:?} {:?} [{}]", m.view.kind, m.view.aspects.iter().map(|p| p.ak.as_str().to_string()).collect::<Vec<_>>().join(", ")))
                })
            })
        };
        for (k, unit) in ["thing unit", "kept unit"].iter().enumerate() {
            let (more, less): (Vec<_>, Vec<_>) = (a.entries[k].difference(&b.entries[k]).collect(), b.entries[k].difference(&a.entries[k]).collect());
            if !more.is_empty() || !less.is_empty() {
                let name = |v: &[&BlobId]| v.iter().map(|bl| format!("{bl:?} ({:?})", commit(bl))).collect::<Vec<_>>().join(", ");
                out.push(format!("  {unit} entries: {} more [{}], {} fewer [{}]", more.len(), name(&more), less.len(), name(&less)));
            }
        }
        if a.opened != b.opened {
            out.push(format!("  opened: {} more, {} fewer", a.opened.difference(&b.opened).count(), b.opened.difference(&a.opened).count()));
        }
        if a.secrets != b.secrets {
            out.push(format!("  secrets: {:?} against {:?}", a.secrets, b.secrets));
        }
        let describe = |n: usize, c: &osis::internals::RawCommitId| {
            osis::internals::with_engine(self.db(n), |e| {
                let m = e.core.st.ix.commits.get(c);
                let author = |t: Tid| (0..self.nodes.len()).find(|k| self.party(*k) == t).map_or(format!("{t}"), |k| format!("node {k}"));
                m.map_or("(no meta)".into(), |m| {
                    let parts: Vec<String> = m.view.aspects.iter().enumerate().map(|(ai, p)| format!("{}{}", p.ak.as_str(), if m.holds(ai) { "" } else { " (header)" })).collect();
                    format!("{c:?} by {} {:?} [{}]", author(m.view.author), m.view.kind, parts.join(", "))
                })
            })
        };
        for c in a.commits.difference(&b.commits) {
            out.push(format!("  commit held more: {}", describe(i, c)));
        }
        for c in b.commits.difference(&a.commits) {
            out.push(format!("  commit held fewer: {}", describe(x, c)));
        }
        if a.holders != b.holders {
            out.push(format!("  holders: {:?} against {:?}", a.holders, b.holders));
        }
        out.join("\n")
    }
}
