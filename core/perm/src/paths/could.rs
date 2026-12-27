//! What could have applied (spec/validity.md §1.9): each part's need met, at every grant it rests on, by an earlier
//! write that could itself have applied, whatever became of that grant since. It decides which role commits a node
//! takes and which grants count for reach.
//!
//! Invariant: whatever some pass applies, on any side, could have applied; and one who never had the power a write
//! needs can make none that could.

use super::parts::{at as reads, Act, Key, Lvl, Need, Parts, Slot, ADMIN, E};
use super::path::shape;
use super::{Commit, PartKind};
use crate::types::{Grant, WriteId};
use osis_base::flat::Map;
use osis_base::{Actor, Role, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// Per grant a part rests on by its path, and what it needs of the one a self-removal lowers.
struct Asks<'a> {
    hops: &'a [(Actor, Tid)],
    need: Need,
    lowers: Option<((Actor, Tid), Lvl, Lvl)>,
}

/// What a value gives and lets grant, its `until` disregarded.
fn gives(v: Option<&Grant>) -> (Lvl, Lvl) {
    reads(v.map(|v| Grant { until: None, ..*v }).as_ref(), None)
}

/// The least a grant write could apply by, `adds` its role where it adds a grant.
fn need(finalize: bool, adds: Lvl) -> Need {
    match (finalize, adds) {
        (true, _) => Need::Role(Role::Write),
        (false, Some(r)) => Need::Lets(r),
        (false, None) => Need::Role(Role::Admin),
    }
}

impl Parts {
    /// Whether grant `name` once gave what `met` asks, before `at`: its actor, where a thing, was made one before.
    fn once(&self, mint: &Map<Tid, Actor>, name: &(Actor, Tid), at: &Key, met: impl Fn((Lvl, Lvl)) -> bool) -> bool {
        if name.0.thing().is_some_and(|g| self.unmade(&g, at)) {
            return false;
        }
        if mint.get(&name.1) == Some(&name.0) && met((ADMIN, ADMIN)) {
            return true;
        }
        self.grant_ids.get(name).is_some_and(|&e| {
            self.ed(e).could.range(..(*at, 0)).any(|&(_, s)| met(gives(self.it(s).value.as_ref())))
        })
    }

    /// The grants that never gave enough before `at`: of one whose actor was made none before, the name of that thing's
    /// making (`GrantInfo::close`), as only that can mend it.
    fn lacks(&self, mint: &Map<Tid, Actor>, a: &Asks<'_>, at: &Key) -> Vec<(Actor, Tid)> {
        let name = |h: &(Actor, Tid)| h.0.thing().filter(|g| self.unmade(g, at)).map_or(*h, |g| (h.0, g));
        let hops = a.hops.iter().filter(|h| !self.once(mint, h, at, |x| a.need.met(x)));
        let lowers = a.lowers.iter().filter(|(e, role, grants)| !self.once(mint, e, at, |(r, g)| r >= *role && g >= *grants)).map(|x| &x.0);
        hops.chain(lowers).map(name).collect()
    }

    /// Whether thing `g` has no making before `at`.
    fn unmade(&self, g: &Tid, at: &Key) -> bool {
        !g.is_public() && self.made(g).is_none_or(|k| k >= *at)
    }

    /// Whether held part `s` could have applied.
    fn could_now(&self, s: Slot) -> bool {
        let it = self.it(s);
        if !it.well {
            return false;
        }
        let hops: Vec<(Actor, Tid)> = it.hops.iter().map(|&h| self.ed(h).name).collect();
        let (role, grants) = gives(it.value.as_ref());
        let lowers = it.leave.then(|| (self.ed(it.e).name, role, grants));
        let need = if it.make { Need::Role(Role::Admin) } else { need(it.finalize, it.gives()) };
        self.lacks(&self.mint, &Asks { hops: &hops, need, lowers }, &it.key).is_empty()
    }

    /// Reads again what could have applied where it may have moved since `begin`: parts in key order, each once, as a
    /// part rests on earlier ones alone.
    pub(super) fn settle_could(&mut self) {
        while let Some((_, s)) = self.due.could.pop_first() {
            self.set_could(s, self.could_now(s));
        }
    }

    /// Part `s` comes to be one that could have applied, or no more: its acts with it.
    pub(super) fn set_could(&mut self, s: Slot, now: bool) {
        let (k, e, make, was) = (self.it(s).key, self.it(s).e, self.it(s).make, self.it(s).could);
        if now == was {
            return;
        }
        if was {
            let acts: Vec<Act> = self.it(s).acts(s).collect();
            for a in acts {
                let on = self.readers(a);
                self.due.moved.extend(on);
                self.due.new.remove(&a);
                self.due.gone.insert(a, (e, k));
            }
        }
        self.items[s].could = now;
        if now {
            let acts: Vec<Act> = self.it(s).acts(s).collect();
            self.due.new.extend(acts);
        }
        self.due.coulds.insert(e);
        if !make && self.it(s).value.is_none() {
            return;
        }
        let first = self.made_at(e);
        crate::types::mark(&mut self.grants[e].could, (k, s), now);
        let then = self.made_at(e);
        // a thing's first making moved: what the grants it holds give, from there
        if let (true, Some(from)) = (make && first != then, first.into_iter().chain(then).min()) {
            let g = self.it(s).on;
            if let Some(w) = first {
                self.firsts_made.remove(&(w, g));
            }
            if let Some(n) = then {
                self.firsts_made.insert((n, g));
            }
            self.thing_moved(g, from);
        }
        // it can only turn those that read otherwise so far
        let on: Vec<_> = self.ed(e).resting.range((k, s)..).chain(self.ed(e).makes.range((k, s)..)).filter(|x| self.it(x.1).could != now).copied().collect();
        self.due.could.extend(on);
    }

    /// The parts resting on grant `e` are read again.
    pub(super) fn due_on(&mut self, e: E) {
        let on: Vec<_> = self.ed(e).resting.iter().chain(&self.ed(e).makes).copied().collect();
        self.due.could.extend(on);
    }

    /// Whether held part `id` could have applied.
    pub(super) fn could(&self, id: &WriteId) -> bool {
        self.part(id).is_some_and(|(_, it)| it.could)
    }

    /// Whether some part of `c`, held or not, could have applied; else the grants that lack a write for one to.
    /// `carried`: the record actors of the things whose records come with it.
    pub(super) fn takes(&self, c: &Commit, carried: &BTreeMap<Tid, Actor>) -> Result<(), BTreeSet<(Actor, Tid)>> {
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
                    let adds = reads(w.value.as_ref(), Some(c.ts)).0.filter(|_| !sh.leave);
                    let (role, grants) = gives(w.value.as_ref());
                    Asks { hops: &sh.hops, need: need(finalize, adds), lowers: sh.leave.then_some(((w.actor, p.on), role, grants)) }
                }
                PartKind::Delta(d) if !p.kind.closes() => Asks { hops: &sh.hops, need: Need::Role(d.needs), lowers: None },
                _ => Asks { hops: &sh.hops, need: Need::Role(Role::Admin), lowers: None },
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
