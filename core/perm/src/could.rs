//! What could have applied (spec/validity.md §1.9): each part's need met by an earlier write on its author's grant that
//! could itself have applied, and signed with a key its author ever had for that, whatever became of the grant or the key
//! since. It decides which role commits a node takes.
//!
//! Invariant: whatever applies, on any side and by any words, could have applied; and one who never had the power a write
//! needs can make none that could.

use crate::parts::{Act, Key, Lvl, Need, Parts, Slot, ADMIN, E};
use crate::types::{mark, Commit, PartKind, WriteId};
use osis_base::{ActorId, Role, Tid};

/// The least a grant write could apply by, `adds` its role where it adds a grant, and the level it is signed at.
fn need(adds: Lvl) -> (Need, Role) {
    (adds.map_or(Need::Role(Role::Admin), Need::Lets), adds.unwrap_or(Role::Admin))
}

/// Why a commit is not taken (`Perm::takes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lacks {
    /// No write gave its author, on this thing, what a part of it needs: one there may mend it.
    Grant(Tid),
    /// Its keys are none its author is known to have had, for what it does.
    Key,
}

impl Parts {
    /// Whether `actor` on `target` was once given what `need` asks, before `at`.
    fn once(&self, name: (ActorId, Tid), at: &Key, need: Need) -> bool {
        self.is_record(&name) && need.met((ADMIN, ADMIN)) || self.grant(&name.0, &name.1).is_some_and(|e| self.ed(e).could.range(..(*at, 0)).any(|&(_, s)| need.met(self.it(s).after())))
    }

    fn had(&self, author: &ActorId, signed: &[osis_base::ActorKeyId], l: Role) -> bool {
        self.actors.level(author, signed) >= Some(l)
    }

    /// Whether held part `s` could have applied.
    fn could_now(&self, s: Slot) -> bool {
        let it = self.it(s);
        if it.dated.is_some() {
            return true;
        }
        if !it.well || !it.idle() && self.is_record(&(it.on, it.on)) {
            return false;
        }
        let (need, l) = if it.leave { (Need::left(it.value.as_ref()), Role::Admin) } else if it.idle() { (Need::Role(Role::Write), Role::Write) } else { need(it.gives()) };
        self.once(self.ed(it.by).name, &it.key.first(), need) && (self.forced.contains(&it.id.0) || self.had(&it.author, &it.signed, l))
    }

    /// Reads again what could have applied where it may have moved since `begin`: parts in key order, as a part rests on
    /// earlier ones alone.
    pub(super) fn settle_could(&mut self) {
        while let Some((_, s)) = self.due.could.pop_first() {
            self.set_could(s, self.could_now(s));
        }
    }

    /// Part `s` comes to be one that could have applied, or no more: its acts with it.
    pub(super) fn set_could(&mut self, s: Slot, now: bool) {
        let (k, e, was, idle) = (self.it(s).key, self.it(s).e, self.it(s).could, self.it(s).idle());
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
        self.follow_doubt(s);
        if now {
            let acts: Vec<Act> = self.it(s).acts(s).collect();
            self.due.new.extend(acts);
        }
        if idle {
            return;
        }
        self.due.coulds.insert(e);
        if self.it(s).value.is_none() {
            return;
        }
        mark(&mut self.grants[e].could, (k, s), now);
        // it can only turn those that read otherwise so far
        let on: Vec<_> = self.ed(e).resting.range((k, s)..).filter(|x| self.it(x.1).could != now).copied().collect();
        self.due.could.extend(on);
    }

    /// The parts resting on grant `e` are read again.
    pub(super) fn due_on(&mut self, e: E) {
        let on: Vec<_> = self.ed(e).resting.iter().copied().collect();
        self.due.could.extend(on);
    }

    /// Whether held part `id` could have applied.
    pub(super) fn could(&self, id: &WriteId) -> bool {
        self.part(id).is_some_and(|(_, it)| it.could)
    }

    /// Whether some part of `c`, held or not, could have applied; else what it lacks.
    pub(super) fn takes(&self, c: &Commit) -> Result<(), Vec<Lacks>> {
        let mut lacking = vec![];
        // before every part of its own: what one of them rests on another for, that one could without
        let at = Key { ts: c.ts, author: c.author, commit: c.id, part: 0 };
        let words = c.word.iter().map(|w| (w.on, Need::Role(Role::Write), Role::Write));
        let parts = c.parts.iter().filter_map(|p| match &p.kind {
            PartKind::Grant(w) if w.actor == p.on || self.is_record(&(p.on, p.on)) => None,
            PartKind::Grant(w) if w.actor == c.author => Some((p.on, Need::left(w.value.as_ref()), Role::Admin)),
            PartKind::Grant(w) => Some(need(w.value.map(|v| v.role))).map(|(n, l)| (p.on, n, l)),
            PartKind::Delta(d) => Some((p.on, Need::Role(d.needs), d.needs)),
            PartKind::None => None,
        });
        for (on, need, l) in parts.chain(words) {
            let (grant, key) = (self.once((c.author, on), &at, need), self.had(&c.author, &c.signed, l));
            if grant && key {
                return Ok(());
            }
            lacking.extend((!grant).then_some(Lacks::Grant(on)));
            lacking.extend((!key).then_some(Lacks::Key));
        }
        Err(lacking)
    }
}
