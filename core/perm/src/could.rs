//! What could have applied (spec/validity.md §1.9): each part's need met by an earlier write on its author's grant that
//! could itself have applied, and signed with a key its author ever had for that, whatever became of the grant or the key
//! since. It decides which role commits a node takes.
//!
//! Invariant: whatever applies, on any side and by any words, could have applied; and one who never had the power a write
//! needs can make none that could.

use crate::parts::{Act, Ground, Key, Lvl, Need, Parts, Slot, E, RECORD};
use crate::types::{mark, signed_at, Commit, PartKind, WriteId};
use osis_base::{ActorId, Role, Tid};

/// By what a grant write giving `gives` could apply, and the level each is signed at.
fn needs(gives: Lvl) -> Vec<(Need, Role)> {
    gives.map_or(vec![(Need::Role(Role::Admin), Role::Admin)], |r| Ground::giving(r).into_iter().flatten().map(|g| (g.need, g.level)).collect())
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
        self.is_record(&name) && need.met(RECORD) || self.grant(&name.0, &name.1).is_some_and(|e| self.ed(e).could.range(..(*at, 0)).any(|&(_, s)| need.met(self.it(s).after())))
    }

    fn had(&self, author: &ActorId, signed: &[osis_base::ActingKeyId], l: Role) -> bool {
        self.actors.level(author, signed) >= Some(l)
    }

    /// Whether held part `s` could have applied.
    fn could_now(&self, s: Slot) -> bool {
        let it = self.it(s);
        if let Some(d) = it.dated {
            // (nothing is answered where nobody speaks)
            return !it.answer() || !self.deaf && !self.against.of(&(d.by, d.on)).is_empty();
        }
        if !it.well {
            return false;
        }
        let needs = if it.leave { vec![(Need::left(it.value.as_ref()), Role::Admin)] } else if it.idle() { vec![(Need::Role(Role::Write), Role::Write)] } else { needs(it.gives()) };
        needs.into_iter().any(|(need, l)| self.once(self.ed(it.by).name, &it.key.first(), need) && (self.forced.contains(&it.id.0) || self.had(&it.author, &it.signed, l)))
    }

    /// No succession is answered from now on.
    pub(super) fn unanswer(&mut self) {
        self.deaf = true;
        let of: Vec<Slot> = self.dated.values().copied().filter(|&s| self.it(s).answer()).collect();
        of.into_iter().for_each(|s| self.set_could(s, false));
        self.settle_could();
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
        let words = c.word.iter().map(|w| (w.on, vec![(Need::Role(Role::Write), Role::Write)]));
        let parts = c.parts.iter().filter_map(|p| match &p.kind {
            // Invariant: what the public has goes by an admin's act alone: whoever comes by holds its keys
            PartKind::Grant(w) if w.actor == c.author && c.author.is_public() => None,
            PartKind::Grant(w) if w.actor == c.author => Some((p.on, vec![(Need::left(w.value.as_ref()), Role::Admin)])),
            PartKind::Grant(w) => Some((p.on, needs(w.value.map(|v| v.role)))),
            PartKind::Delta(d) => Some((p.on, vec![(Need::Role(d.needs), signed_at(d.needs))])),
            PartKind::None => None,
        });
        for (on, need, l) in parts.chain(words).flat_map(|(on, needs)| needs.into_iter().map(move |(n, l)| (on, n, l))) {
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
