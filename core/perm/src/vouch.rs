//! What a node has to say (spec/validity.md §1.8, spec/actors.md §5.4): what fell to a lowering, or may be another's by a
//! succession, though it was had in time or its writer is in; and what of that would stand by its word.

use crate::actors::Rivals;
use crate::content::{FactClass, Store};
use crate::judge::{Asks, Verdict};
use crate::look::Look;
use crate::parts::{giving, Key, Need, E};
use crate::perm::Perm;
use crate::types::{Commit, CommitList, Content, Word, WriteId};
use osis_base::{ActorKeyId, CommitId, Role, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// Per commit of a lowering or a succession, commits to name against it.
pub type Words = BTreeMap<CommitId, BTreeSet<CommitId>>;

impl<S: Store + Clone> Perm<S> {
    /// Per thing on which a part of held commit `c` does not count, the commits of the standing lowerings that a word for it
    /// would have to answer, none doing so: those whose list does not name it, and where one that does was itself struck, what
    /// struck that. A part with no role there but for the lowerings aside.
    pub fn fell_to(&self, c: &CommitId) -> BTreeMap<Tid, BTreeSet<CommitId>> {
        let l = self.look();
        let mut out: BTreeMap<Tid, BTreeSet<CommitId>> = BTreeMap::new();
        for (s, it) in self.acts_of(c).filter(|x| x.1.could) {
            for a in it.acts(s).filter(|&a| (a == giving(s) || it.takes()) && l.r.verdict(a) == Verdict::Falls) {
                let (e, n) = self.parts.need(a);
                if l.r.has(l.p, &l, e, n, it.key.first()) {
                    strikers(&l, e, n, it.key.last(), it.leave.then_some(it.e), &it.asks(), out.entry(it.on).or_default());
                }
            }
        }
        for f in self.facts.store.of_commit(c, None).iter().filter_map(|id| self.facts.store.get(id)) {
            let roles: &[Role] = match f.class {
                FactClass::Purge(_) => &[Role::Admin, Role::Write],
                FactClass::Plain | FactClass::Role => std::slice::from_ref(&f.needs),
                FactClass::Snapshot { .. } => continue,
            };
            let names = self.facts.named_as(&f);
            for &role in roles.iter().filter(|&&r| !self.facts.allowed(&l, &f, r) && l.has(&f.grant(), r, f.pos)) {
                let Some(e) = l.p.grant(&f.author, &f.on) else { continue };
                strikers(&l, e, Need::Role(role), f.pos, None, &self.facts.asks(&f, role, &names), out.entry(f.on).or_default());
            }
        }
        out.retain(|_, r| !r.is_empty());
        out
    }

    /// Whether a part of held commit `c` on `on` counts.
    fn counts(&self, c: &CommitId, on: &Tid) -> bool {
        self.acts_of(c).any(|(_, it)| it.on == *on && self.look().applies(&it.id))
            || self.facts.store.of_commit(c, Some(on)).iter().any(|id| match self.request_roles(id) {
                Some(r) => r.admin || r.write,
                None => self.content(id) == Some(Content::Valid),
            })
    }

    /// Held commit `c`: its author, keys and when it came.
    fn signed(&self, c: &CommitId) -> Option<(Tid, Vec<ActorKeyId>, u64)> {
        if let Some(it) = self.parts.commits.get(c).and_then(|v| v.first()).map(|&s| self.parts.it(s)) {
            return Some((it.author, it.signed.to_vec(), it.received));
        }
        let f = self.facts.store.of_commit(c, None).first().and_then(|id| self.facts.store.get(id))?;
        Some((f.author, f.signed.to_vec(), f.received))
    }

    /// The author of held commit `c`, and those of the words against successions that name it.
    pub fn signers_for(&self, c: &CommitId) -> BTreeSet<Tid> {
        let words = self.parts.actors.successions_of(&self.signed(c).map(|x| x.0).unwrap_or(Tid::PUBLIC)).into_iter().flat_map(|s| self.parts.vouched.of(&(s, *c)).iter().copied().collect::<Vec<_>>());
        let by: BTreeSet<Tid> = words.map(|w| self.parts.it(w).author).collect();
        by.into_iter().chain(self.signed(c).map(|x| x.0)).collect()
    }

    /// The level at which held commit `c` is to be its author's for all its parts on `on` to count, of what its keys were ever
    /// of. (One key may be that of every level: what a writer may speak for goes by the part.)
    fn level(&self, c: &CommitId, on: &Tid, author: &Tid, keys: &[ActorKeyId]) -> Option<Role> {
        let top = self.parts.actors.level(author, keys)?;
        let items = self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).map(|&s| self.parts.it(s)).filter(|it| it.on == *on);
        let acts = items.map(|it| if it.idle() || it.takes() { top } else { it.gives().unwrap_or(top) });
        let facts = self.facts.store.of_commit(c, Some(on)).into_iter().filter_map(|id| self.facts.store.get(&id)).map(|f| if matches!(f.class, FactClass::Purge(_)) { top } else { f.needs });
        Some(acts.chain(facts).max().map_or(top, |l| l.min(top)))
    }

    /// What a word that held commit `c` is its author's is asked for, on `on`.
    fn as_whole<'a>(&self, c: &'a CommitId, on: &Tid, l: Role) -> Option<Asks<'a>> {
        if let Some(it) = self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).map(|&s| self.parts.it(s)).find(|it| it.on == *on) {
            return Some(Asks { names: std::slice::from_ref(c), ..it.asks() });
        }
        let f = self.facts.store.of_commit(c, Some(on)).first().and_then(|id| self.facts.store.get(id))?;
        Some(self.facts.asks(&f, l, std::slice::from_ref(c)))
    }

    pub(super) fn is_authored(&self, c: &CommitId, on: &Tid) -> bool {
        let Some((author, keys, received)) = self.signed(c) else { return false };
        let Some(l) = self.level(c, on, &author, &keys) else { return false };
        self.as_whole(c, on, l).is_some_and(|x| self.look().authored(&Asks { role: l, ..x }, &keys, received))
    }

    /// The successions against which a word for held commit `c` on `on` is owed by whoever may give it (spec/actors.md §5.4),
    /// none standing whichever of rivals a node goes by: `is_in`, whether who wrote it is in, where this node is behind its author.
    pub fn unsaid(&self, c: &CommitId, on: &Tid, is_in: bool) -> BTreeSet<CommitId> {
        let Some((author, keys, received)) = self.signed(c) else { return BTreeSet::new() };
        let Some(l) = self.level(c, on, &author, &keys) else { return BTreeSet::new() };
        let against = self.parts.actors.against(&author, &keys, l, received);
        if against.is_empty() {
            return BTreeSet::new();
        }
        let counts = self.counts(c, on);
        let Some(x) = self.as_whole(c, on, l) else { return BTreeSet::new() };
        // (of a rival on a line of its own only what came before it: whatever is written since fails it too, a vouch as well, so
        // there would be no end to it)
        let before = |s: &CommitId| !self.parts.actors.apart(&author, s) || self.parts.actors.succession(s).is_some_and(|s| received < s.received);
        against.into_iter().filter(|(s, in_time)| (is_in && before(s) || counts && *in_time) && !self.spoken_firmly(s, &x, l)).map(|x| x.0).collect()
    }

    /// Whether a word for `x` against succession `s` stands at level `l` that also passes each succession held, gone by here or
    /// not. Invariant: one that stands here alone, as this node goes by the rival its writer signed for, is not the last to be
    /// said: a node that goes by another, or by both, does not read it.
    fn spoken_firmly(&self, s: &CommitId, x: &Asks<'_>, l: Role) -> bool {
        self.look().speakers(s, x, l).into_iter().any(|w| {
            let it = self.parts.it(w);
            let level = if it.author == x.author { l } else { x.other.map_or(l, |r| r.max(l)) };
            let auth = self.parts.actors.auth(&it.author, &it.signed, level, Rivals::All);
            let own = it.asks();
            auth.holds(it.received, |c| self.look().spoken(c, &own, level))
        })
    }

    /// The lowerings against which a word for held commit `c` on `on` is owed: those it fell to that no word answers, of the
    /// ones it came in time against (spec/validity.md §1.8 Unasked), but that of a grant `by` rests on.
    fn unanswered_by(&self, c: &CommitId, on: &Tid, by: &Tid) -> BTreeSet<CommitId> {
        let Some((_, _, received)) = self.signed(c) else { return BTreeSet::new() };
        let of = self.fell_to(c).remove(on).unwrap_or_default();
        let ok = |r: &CommitId| self.acts_of(r).all(|(_, it)| received <= it.key.ts.wall_ms().0 && received < it.received && self.parts.ed(it.e).name.0 != *by);
        of.into_iter().filter(ok).collect()
    }

    /// The words that `by`, a vouch of this node with an ID, keys and stamp and nothing to say yet, has to say on `on` of the
    /// commits `of`, each to go in a vouch of its own. `is_in`: whether this node wrote a commit, or is behind its author and who
    /// wrote it is in. Those against a lowering are tried first: what would open a fork or take down the vouch or the
    /// lowering is for people, so then it speaks for no taking, and where the rest would, for nothing.
    pub fn owed(&self, by: &Commit, on: &Tid, of: &BTreeSet<CommitId>, is_in: &dyn Fn(&CommitId) -> bool) -> Vec<Word> {
        let mut out = Words::new();
        // (a vouch says nothing against what takes its own keys: it would need a word itself, and so on without end)
        let level = self.parts.actors.level(&by.author, &by.signed).unwrap_or(Role::Sync);
        let own = self.parts.actors.against(&by.author, &by.signed, level, by.received);
        for c in of {
            // (without the keys of each rival it says only what nobody has said here)
            for s in self.unsaid(c, on, is_in(c)).into_iter().filter(|s| !own.contains_key(s) && (own.is_empty() || !self.says(c, on, s, false))) {
                out.entry(s).or_default().insert(*c);
            }
        }
        let mut with = self.clone();
        with.add(&vouches(by, on, &out));
        // (what would not stand is not said)
        out = out.into_iter().map(|(s, l)| (s, l.into_iter().filter(|c| with.says(c, on, &s, own.is_empty())).collect::<BTreeSet<_>>())).filter(|x| !x.1.is_empty()).collect();
        let mut low = Words::new();
        for c in of {
            for r in with.unanswered_by(c, on, &by.author) {
                low.entry(r).or_default().insert(*c);
            }
        }
        out.extend(with.vouching(by, on, low));
        // those named against the same go together
        let mut per: BTreeMap<CommitId, BTreeSet<CommitId>> = BTreeMap::new();
        for (r, l) in out {
            for c in l {
                per.entry(c).or_default().insert(r);
            }
        }
        let mut words: BTreeMap<BTreeSet<CommitId>, BTreeSet<CommitId>> = BTreeMap::new();
        for (c, a) in per {
            words.entry(a).or_default().insert(c);
        }
        words.into_iter().map(|(a, n)| Word { on: *on, names: CommitList::new(n), against: a.into_iter().collect() }).collect()
    }

    /// Whether a word for `c` on `on` against succession `s` stands (`firmly`: `spoken_firmly`).
    fn says(&self, c: &CommitId, on: &Tid, s: &CommitId, firmly: bool) -> bool {
        let Some((author, keys, _)) = self.signed(c) else { return false };
        let Some(l) = self.level(c, on, &author, &keys) else { return false };
        self.as_whole(c, on, l).is_some_and(|x| if firmly { self.spoken_firmly(s, &x, l) } else { self.look().spoken(s, &x, l) })
    }

    /// What of `words` against lowerings, had in time, `by` says: as far as it would then count, where it does not now.
    fn vouching(&self, by: &Commit, on: &Tid, mut words: Words) -> Words {
        let forks = |p: &Perm<S>| -> BTreeSet<WriteId> { p.open_forks().iter().flatten().copied().chain(p.undecided_acts()).collect() };
        let was = forks(self);
        let took: Vec<WriteId> = words.keys().flat_map(|r| self.takings(r)).filter(|w| self.taken(w) == Some(true)).collect();
        while !words.is_empty() {
            let mut then = self.clone();
            then.add(&vouches(by, on, &words));
            let sound = !took.iter().any(|w| then.taken(w) != Some(true)) && then.last_role(&by.author, on) == self.last_role(&by.author, on) && forks(&then).is_subset(&was);
            let n = words.values().map(BTreeSet::len).sum::<usize>();
            words.values_mut().for_each(|l| l.retain(|c| if sound { then.counts(c, on) } else { self.takings(c).is_empty() }));
            if words.values().map(BTreeSet::len).sum::<usize>() == n {
                let gains = sound && words.values().flatten().any(|c| !self.counts(c, on));
                return if gains { words } else { Words::new() };
            }
            words.retain(|_, l| !l.is_empty());
        }
        words
    }
}

/// `by` as vouches with `words`, one each. (IDs no commit has: what they are orders nothing.)
fn vouches(by: &Commit, on: &Tid, words: &Words) -> Vec<Commit> {
    let one = |(n, (r, l)): (u64, (&CommitId, &BTreeSet<CommitId>))| {
        let mut id = [0xff; 32];
        for (d, s) in id.iter_mut().zip(n.to_be_bytes()) {
            *d = s;
        }
        Commit { id: CommitId(id), word: Some(Word { on: *on, names: CommitList::new(l.iter().copied()), against: vec![*r] }), parts: vec![], ..by.clone() }
    };
    (0u64..).zip(words).map(one).collect()
}

/// The commits of the standing lowerings of `e` after `k` that strike what needs `need` there, by which no word for `x` stands, into `out`.
/// `own`: the grant a self-revoke lowers.
fn strikers(l: &Look<'_>, e: E, need: Need, k: Key, own: Option<E>, x: &Asks<'_>, out: &mut BTreeSet<CommitId>) {
    for r in l.standing_since(e, k, need, own == Some(e)) {
        let it = l.p.it(r);
        if !l.words(r, x).is_empty() || out.contains(&it.id.0) {
            continue;
        }
        if x.names.iter().any(|c| it.names(c)) {
            strikers(l, it.by, Need::Role(x.role), it.key.last(), None, x, out);
        } else {
            out.insert(it.id.0);
        }
    }
}
