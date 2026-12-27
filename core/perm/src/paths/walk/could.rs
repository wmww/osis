//! What could have applied (spec/validity.md §1.9): each part's need met, at every grant it rests on, by an earlier
//! write that could itself have applied, whatever became of that grant since. It decides which role commits a node
//! takes and which grants count for reach.
//!
//! Invariant: whatever some pass applies, on any side, could have applied; and one who never had the power a write
//! needs can make none that could.

use super::super::path::shape;
use super::super::{Changed, Commit, PartKind};
use super::*;

/// Per grant a part rests on by its path, and what it needs of the one a self-removal lowers.
struct Asks<'a> {
    hops: &'a [(Actor, Tid)],
    need: Need,
    lowers: Option<((Actor, Tid), Lvl, Lvl)>,
}

/// What a value gives and lets grant, its `until` disregarded.
fn gives(v: Option<&Grant>) -> (Lvl, Lvl) {
    let role = v.map(|v| v.role);
    (role, grantable(role, flag(v)))
}

/// The least a grant write could apply by, `adds` its role where it adds a grant.
fn need(finalize: bool, adds: Lvl) -> Need {
    match (finalize, adds) {
        (true, _) => Need::Role(Some(Role::Write)),
        (false, Some(r)) => Need::Flag(Some(r)),
        (false, None) => Need::Role(ADMIN),
    }
}

impl Walk {
    /// Whether grant `name` once gave what `met` asks, before `at`.
    fn once(&self, mint: &Map<Tid, Actor>, name: &(Actor, Tid), at: &Key, met: impl Fn(Lvl, Lvl) -> bool) -> bool {
        if mint.get(&name.1) == Some(&name.0) && met(ADMIN, ADMIN) {
            return true;
        }
        self.grant_ids.get(name).is_some_and(|&e| {
            self.ed(e).could.range(..(*at, 0)).any(|&(_, s)| {
                let (role, grants) = gives(self.it(s).value.as_ref());
                met(role, grants)
            })
        })
    }

    /// The grants that never gave enough before `at`.
    fn lacks(&self, mint: &Map<Tid, Actor>, a: &Asks<'_>, at: &Key) -> Vec<(Actor, Tid)> {
        let hops = a.hops.iter().filter(|h| !self.once(mint, h, at, |r, g| a.need.met(r, g)));
        let lowers = a.lowers.iter().filter(|(e, role, grants)| !self.once(mint, e, at, |r, g| r >= *role && g >= *grants)).map(|x| &x.0);
        hops.chain(lowers).copied().collect()
    }

    /// Whether held part `s` could have applied.
    fn could_now(&self, s: Slot) -> bool {
        let it = self.it(s);
        if !it.live || !it.well {
            return false;
        }
        let hops: Vec<(Actor, Tid)> = it.hops.iter().map(|&h| self.ed(h).name).collect();
        let (role, grants) = gives(it.value.as_ref());
        let lowers = it.leave.then(|| (self.ed(it.e).name, role, grants));
        self.lacks(&self.mint, &Asks { hops: &hops, need: need(it.finalize, it.flag_grant()), lowers }, &it.key).is_empty()
    }

    /// Reads again what could have applied where it may have moved since `begin`: parts in key order, each once, as a
    /// part rests on earlier ones alone.
    pub(in crate::paths) fn settle_could(&mut self) {
        let mut due = std::mem::take(&mut self.journal.could);
        while let Some((k, s)) = due.pop_first() {
            let (now, was) = (self.could_now(s), self.it(s).could);
            if now == was {
                continue;
            }
            self.items[s].could = now;
            let e = self.it(s).e;
            self.journal.coulds.insert(e);
            if self.it(s).value.is_none() {
                continue;
            }
            if now {
                self.grants[e].could.insert((k, s));
            } else {
                self.grants[e].could.remove(&(k, s));
            }
            // it can only turn those that read otherwise so far
            let on: Vec<_> = self.ed(e).resting.range((k, s)..).filter(|x| self.it(x.1).could != now).copied().collect();
            due.extend(on);
        }
    }

    /// A held part goes: those resting on what it gave are read again.
    pub(super) fn forget_could(&mut self, s: Slot) {
        let (k, e) = (self.it(s).key, self.it(s).e);
        self.journal.could.remove(&(k, s));
        if self.items[s].could {
            self.items[s].could = false;
            self.journal.coulds.insert(e);
            self.grants[e].could.remove(&(k, s));
            self.due_on(e);
        }
    }

    /// The parts resting on grant `e` are read again.
    pub(super) fn due_on(&mut self, e: E) {
        let on: Vec<_> = self.ed(e).resting.iter().copied().collect();
        self.journal.could.extend(on);
    }

    /// The grants a write of which came or went as one that could have applied.
    pub(super) fn coulds(&self, of: BTreeSet<E>, ch: &mut Changed) {
        ch.could = of.into_iter().map(|e| self.ed(e).name).collect();
    }

    /// Whether held part `id` could have applied.
    pub(in crate::paths) fn could(&self, id: &WriteId) -> bool {
        self.ids.get(id).is_some_and(|&s| self.it(s).could)
    }

    /// Whether some part of `c`, held or not, could have applied; else the grants that lack a write for one to.
    /// `carried`: the record actors of the things whose records come with it.
    pub(in crate::paths) fn takes(&self, c: &Commit, carried: &BTreeMap<Tid, Actor>) -> Result<(), BTreeSet<(Actor, Tid)>> {
        let mut mint = self.mint.clone();
        mint.extend(carried.iter().filter(|(t, _)| self.mint.get(*t).is_none()).map(|(t, a)| (*t, *a)));
        let mut lacking = BTreeSet::new();
        // before every part of its own: what one of them rests on another for, that one could without
        let at = Key { ts: c.ts, author: c.author, commit: c.id, part: 0 };
        for p in &c.parts {
            let (actor, class) = match &p.kind {
                PartKind::None => continue,
                PartKind::Grant(w) => (Some(w.actor), true),
                k => (None, k.closes()),
            };
            let sh = shape(&mint, c.key, c.author, &p.path, p.direct, p.on, actor, class);
            if !sh.well {
                continue;
            }
            let asks = match &p.kind {
                PartKind::Grant(w) => {
                    let finalize = w.value.is_none() && w.frontier.is_none() && !sh.leave && w.actor != Actor::Thing(c.author);
                    let adds = alive(w.value.as_ref(), c.ts).filter(|_| !sh.leave);
                    let (role, grants) = gives(w.value.as_ref());
                    Asks { hops: &sh.hops, need: need(finalize, adds), lowers: sh.leave.then_some(((w.actor, p.on), role, grants)) }
                }
                PartKind::Delta(d) if !p.kind.closes() => Asks { hops: &sh.hops, need: Need::Role(Some(d.needs)), lowers: None },
                _ => Asks { hops: &sh.hops, need: Need::Role(ADMIN), lowers: None },
            };
            let lacks = self.lacks(&mint, &asks, &at);
            if lacks.is_empty() {
                return Ok(());
            }
            lacking.extend(lacks);
        }
        Err(lacking)
    }
}
