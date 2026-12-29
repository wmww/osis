//! What a node has to say (spec/validity.md §1.8, spec/actors.md §5.4): what fell to a lowering, or may be another's by a
//! succession, though it was had in time or its writer is in; and what of that would stand by its word.

use crate::content::{FactClass, Store};
use crate::actors::Rivals;
use crate::judge::{Asks, Class, Verdict};
use crate::look::Look;
use crate::parts::{Dated, Key, Need, E};
use crate::perm::Perm;
use crate::types::{signed_at, Commit, CommitList, Content, Word, WriteId};
use osis_base::{ActorId, ActorKeyId, CommitId, Role, SuccessionId, Tid, Ts};
use std::collections::{BTreeMap, BTreeSet};

/// Per commit of a lowering or a succession, what to name against it: commits and successions.
pub type Words = BTreeMap<CommitId, BTreeSet<CommitId>>;

impl<S: Store + Clone> Perm<S> {
    /// Per thing on which a part of held commit `c` does not count, the commits of the standing lowerings that a word for it
    /// would have to answer, none doing so: those whose list does not name it, and where one that does was itself struck, what
    /// struck that. A part with no role there but for the lowerings aside.
    pub fn fell_to(&self, c: &CommitId) -> BTreeMap<Tid, BTreeSet<CommitId>> {
        let l = self.look();
        let mut out: BTreeMap<Tid, BTreeSet<CommitId>> = BTreeMap::new();
        for (s, it) in self.acts_of(c).filter(|x| x.1.could) {
            for g in it.acts(s).filter(|&a| l.r.verdict(a) == Verdict::Falls).flat_map(|a| self.parts.grounds(a)) {
                let (e, n) = (it.by, g.need);
                if l.r.has(l.p, &l, e, n, it.key.first(), it.who()) {
                    strikers(&l, e, n, it.key.last(), it.leave.then_some(it.e), &it.asks(), out.entry(it.on).or_default());
                }
            }
        }
        for f in self.facts.store.of_commit(c, None).iter().filter_map(|id| self.facts.store.get(id)) {
            let roles: &[Role] = match f.class {
                FactClass::Purge(_) => &[Role::Admin, Role::Write],
                FactClass::Plain | FactClass::Role | FactClass::Snapshot { .. } => std::slice::from_ref(&f.needs),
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
            || self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).any(|&s| self.parts.it(s).against.is_some() && self.parts.it(s).on == *on && self.look().is_mine(s))
            || self.parts.actors.named(c).is_some_and(|s| self.dated_by(&s.id, &s.actor).iter().any(|d| d.on == *on && self.takes_by_date(d, &s.actor)))
    }

    /// What successions of `f` may take of what is held on `on`, by their dates.
    fn dated_on(&self, f: &ActorId, on: &Tid) -> BTreeSet<Dated> {
        let acts = self.parts.grant(f, on).into_iter().flat_map(|e| self.parts.ed(e).resting.iter()).filter_map(|x| self.parts.it(x.1).dated).filter(|d| d.need != Need::Words);
        acts.chain(self.dated_texts(f, self.parts.actors.late(f)).filter(|d| d.on == *on)).collect()
    }

    /// What succession `s` of `f` may take by its date.
    fn dated_by(&self, s: &SuccessionId, f: &ActorId) -> BTreeSet<Dated> {
        let acts = self.parts.dated_by.of(s).iter().filter_map(|&x| self.parts.it(x).dated).filter(|d| d.need != Need::Words).collect::<Vec<_>>();
        acts.into_iter().chain(self.dated_texts(f, self.parts.actors.late_by(s, false)).filter(|d| d.by == *s)).collect()
    }

    /// Of content, by what keys signed it and when it came.
    fn dated_texts<'a>(&'a self, f: &'a ActorId, late: Vec<(ActorKeyId, u64, u64)>) -> impl Iterator<Item = Dated> + 'a {
        let texts = late.into_iter().flat_map(|(k, after, by)| self.facts.store.signed(f, &k, after, by)).filter_map(|id| self.facts.store.get(&id));
        texts.flat_map(|t| {
            let by = self.parts.actors.auth(f, &t.signed, signed_at(t.needs), Rivals::Own).dated(t.received);
            by.into_iter().map(move |by| Dated { by, on: t.on, need: Need::Role(t.needs) })
        })
    }

    /// Whether `d`, of `f`, takes what it does here.
    fn takes_by_date(&self, d: &Dated, f: &ActorId) -> bool {
        self.look().takes_by_date(&d.by, &Asks { names: &[], on: d.on, role: Role::Admin, class: Class::Asked, author: *f, ts: Ts::ZERO, other: Role::Admin }, d.need)
    }

    /// Whether what held commit `c` does on `on` may be taken by the date of its author's succession `s`, by one who trusts
    /// nothing (spec/actors.md §5.4).
    fn may_be_dated(&self, c: &CommitId, on: &Tid, s: &SuccessionId, author: &ActorId) -> bool {
        self.dated_needs(c, on).into_iter().any(|need| self.may_take(Dated { by: *s, on: *on, need }, author))
    }

    /// By what a succession's date takes what held commit `c` does on `on`, each part.
    fn dated_needs(&self, c: &CommitId, on: &Tid) -> Vec<Need> {
        let items = self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).filter(|&&x| self.parts.it(x).on == *on);
        let needs = items.flat_map(|&x| if self.parts.it(x).idle() { vec![Need::Role(Role::Write)] } else { self.parts.it(x).acts(x).flat_map(|a| self.parts.grounds(a)).map(|g| g.dated).collect() });
        let facts = self.facts.store.of_commit(c, Some(on)).into_iter().filter_map(|id| self.facts.store.get(&id)).map(|f| Need::Role(f.needs));
        needs.chain(facts).collect()
    }

    /// Held commit `c`: its author, keys and when it came.
    fn signed(&self, c: &CommitId) -> Option<(ActorId, Vec<ActorKeyId>, u64)> {
        if let Some(it) = self.parts.commits.get(c).and_then(|v| v.first()).map(|&s| self.parts.it(s)) {
            return Some((it.author, it.signed.to_vec(), it.received));
        }
        let f = self.facts.store.of_commit(c, None).first().and_then(|id| self.facts.store.get(id))?;
        Some((f.author, f.signed.to_vec(), f.received))
    }

    /// The level at which held commit `c` is to be its author's for all its parts on `on` to count, of what its keys were ever
    /// of. (One key may be that of every level: what a writer may speak for goes by the part.)
    fn level(&self, c: &CommitId, on: &Tid, author: &ActorId, keys: &[ActorKeyId]) -> Option<Role> {
        let top = self.parts.actors.level(author, keys)?;
        let items = self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).map(|&s| self.parts.it(s)).filter(|it| it.on == *on);
        let acts = items.map(|it| if it.idle() || it.takes() || self.look().as_admin(it) { top } else { Role::Write });
        let facts = self.facts.store.of_commit(c, Some(on)).into_iter().filter_map(|id| self.facts.store.get(&id)).map(|f| if matches!(f.class, FactClass::Purge(_)) { top } else { signed_at(f.needs) });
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
    /// none standing: `is_in`, whether who wrote it is in, where this node is behind its author.
    pub fn unsaid(&self, c: &CommitId, on: &Tid, is_in: impl FnOnce() -> bool) -> BTreeSet<SuccessionId> {
        let Some((author, keys, received)) = self.signed(c) else { return BTreeSet::new() };
        let Some(l) = self.level(c, on, &author, &keys) else { return BTreeSet::new() };
        let against = self.parts.actors.against(&author, &keys, l, received);
        if against.is_empty() {
            return BTreeSet::new();
        }
        // (one whose word is asked for had it in time, whatever somebody answered since: else what nobody had is what is heard first)
        let counts = self.counts(c, on) || against.keys().any(|s| !self.parts.against.of(&(*s, *on)).is_empty()) && self.heeding_no_answer().counts(c, on);
        let is_in = is_in();
        let Some(x) = self.as_whole(c, on, l) else { return BTreeSet::new() };
        // (nor for what is signed for an end alone that it does not come to: each side would speak for the other's words, without end)
        let is_in = is_in && !self.parts.actors.beside(&author, &keys, l);
        let had = |s: &SuccessionId| self.parts.actors.succession(s).is_some_and(|x| received < x.received) && !self.may_be_dated(c, on, s, &author);
        against.into_iter().filter(|(s, in_time)| (is_in || counts && (*in_time || had(s))) && !self.all_spoken(c, on, s, &x, l)).map(|x| x.0).collect()
    }

    /// Whether held role commit `c` is hidden on `on` by a succession that nobody answers there (spec/actors.md §5.5).
    pub fn lacks_answer(&self, c: &CommitId, on: &Tid) -> bool {
        let hidden = |s| self.parts.doubt.contains(s) && self.parts.it(*s).on == *on && !self.look().is_mine(*s);
        self.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).any(hidden)
            && self.signed(c).is_some_and(|(f, keys, at)| self.parts.actors.against(&f, &keys, Role::Admin, at).keys().any(|s| !self.look().is_answered(s, *on)))
    }

    /// The lowerings against which a word for held commit `c` on `on` is owed: those it fell to that no word answers, of the
    /// ones it came in time against (spec/validity.md §1.8 Unasked), but that of a grant `by` rests on.
    fn unanswered_by(&self, c: &CommitId, on: &Tid, by: &ActorId) -> BTreeSet<CommitId> {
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
        // first that a succession a lowering of its actor's grant does not name goes on taking what it does by its date: what that
        // takes is not to be spoken for
        let mut dated = Words::new();
        for f in self.parts.on_thing.of(on).iter().map(|&e| self.parts.ed(e).name.0).filter(|f| *f != by.author) {
            for d in self.dated_on(&f, on) {
                for r in self.unnamed(&d, &f, &by.author) {
                    dated.entry(r).or_default().insert(d.by.into());
                }
            }
        }
        dated = self.vouching(by, on, dated);
        let mut with = self.clone();
        with.add(&vouches(by, on, &dated, 0));
        for c in of {
            for s in with.unsaid(c, on, || is_in(c)).into_iter().filter(|s| !own.contains_key(s)) {
                out.entry(s.into()).or_default().insert(*c);
            }
        }
        with.add(&vouches(by, on, &out, 1));
        // (what would not stand is not said)
        out = out.into_iter().map(|(s, l)| (s, l.into_iter().filter(|c| with.says(c, on, &SuccessionId(s.0))).collect::<BTreeSet<_>>())).filter(|x| !x.1.is_empty()).collect();
        let mut low = Words::new();
        for c in of {
            for r in with.unanswered_by(c, on, &by.author) {
                low.entry(r).or_default().insert(*c);
            }
        }
        for (r, l) in with.vouching(by, on, low).into_iter().chain(dated) {
            out.entry(r).or_default().extend(l);
        }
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
        let mut said: Vec<Word> = words.into_iter().map(|(a, n)| Word { on: *on, names: CommitList::new(n), against: a.into_iter().collect() }).collect();
        // what hides role commits that nobody here has a word for is answered by a vouch that names nothing (spec/actors.md §5.5)
        with.add(&vouches(by, on, &said.iter().zip(0u8..).flat_map(|(w, _)| w.against.iter().map(|r| (*r, w.names.commits().iter().copied().collect()))).collect(), 3));
        let hidden = with.hidden().into_iter().filter(|c| with.parts.commits.get(c).into_iter().flat_map(|v| v.iter()).any(|&s| with.parts.it(s).on == *on));
        let asked: BTreeSet<SuccessionId> = hidden.filter_map(|c| self.signed(&c)).flat_map(|(f, keys, at)| self.parts.actors.against(&f, &keys, Role::Admin, at).into_keys()).filter(|s| !own.contains_key(s)).collect();
        for s in asked.into_iter().filter(|s| !with.look().is_answered(s, *on)).collect::<Vec<_>>() {
            let mut then = with.clone();
            then.add(&vouches(by, on, &BTreeMap::from([(s.into(), BTreeSet::new())]), 4));
            if then.look().is_answered(&s, *on) {
                said.push(Word { on: *on, names: CommitList::default(), against: vec![s.into()] });
            }
        }
        said
    }

    /// The things on which succession `s` would go on taking what it does by its date, were a word for that said against a
    /// lowering of its actor's grant that it came in time against (`owed`).
    pub fn struck_dates(&self, s: &SuccessionId) -> BTreeSet<Tid> {
        let Some(f) = self.parts.actors.succession(s).map(|s| s.actor) else { return BTreeSet::new() };
        self.dated_by(s, &f).iter().filter(|d| !self.unnamed(d, &f, &ActorId::NONE).is_empty()).map(|d| d.on).collect()
    }

    /// The lowerings that strike `d`, what a succession of `f` took by its date, no word for that standing: those it came in time
    /// against, but of the grant `by` rests on.
    fn unnamed(&self, d: &Dated, f: &ActorId, by: &ActorId) -> Vec<CommitId> {
        let l = self.look();
        let Some((e, it, c)) = self.parts.grant(f, &d.on).and_then(|e| Some((e, self.parts.as_dated(*d, *f, e)?, self.parts.actors.succession(&d.by)?))) else { return vec![] };
        if self.takes_by_date(d, f) || !l.r.has(l.p, &l, e, d.need, it.key.first(), it.who()) {
            return vec![];
        }
        let mut of = BTreeSet::new();
        strikers(&l, e, d.need, it.key.last(), None, &it.asks(), &mut of);
        let in_time = |r: &CommitId| self.acts_of(r).all(|(_, r)| c.received <= r.key.ts.wall_ms().0 && c.received < r.received && self.parts.ed(r.e).name.0 != *by);
        of.into_iter().filter(in_time).collect()
    }

    /// Whether for each part of `c` on `on` a word against succession `s` stands.
    fn all_spoken(&self, c: &CommitId, on: &Tid, s: &SuccessionId, x: &Asks<'_>, l: Role) -> bool {
        self.dated_needs(c, on).into_iter().all(|need| self.look().spoken(s, x, l, need))
    }

    /// Whether a word for `c` on `on` against succession `s` stands.
    fn says(&self, c: &CommitId, on: &Tid, s: &SuccessionId) -> bool {
        let Some((author, keys, _)) = self.signed(c) else { return false };
        let Some(l) = self.level(c, on, &author, &keys) else { return false };
        self.as_whole(c, on, l).is_some_and(|x| self.all_spoken(c, on, s, &x, l))
    }

    /// What of `words` against lowerings, had in time, `by` says: as far as it would then count, where it does not now.
    fn vouching(&self, by: &Commit, on: &Tid, mut words: Words) -> Words {
        let forks = |p: &Perm<S>| -> BTreeSet<WriteId> { p.open_forks().iter().flatten().copied().chain(p.undecided_acts()).collect() };
        let was = forks(self);
        let took: Vec<WriteId> = words.keys().flat_map(|r| self.takings(r)).filter(|w| self.taken(w) == Some(true)).collect();
        while !words.is_empty() {
            let mut then = self.clone();
            then.add(&vouches(by, on, &words, 2));
            let sound = !took.iter().any(|w| then.taken(w) != Some(true)) && then.last_role(&by.author, on) == self.last_role(&by.author, on) && forks(&then).is_subset(&was);
            let n = words.values().map(BTreeSet::len).sum::<usize>();
            words.values_mut().for_each(|l| l.retain(|c| if sound { then.counts(c, on) } else { self.takings(c).is_empty() && self.parts.actors.named(c).is_none() }));
            if words.values().map(BTreeSet::len).sum::<usize>() == n {
                let gains = sound && words.values().flatten().any(|c| !self.counts(c, on));
                return if gains { words } else { Words::new() };
            }
            words.retain(|_, l| !l.is_empty());
        }
        words
    }
}

/// `by` as vouches with `words`, one each. (IDs no commit has, others for each `set`: what they are orders nothing.)
fn vouches(by: &Commit, on: &Tid, words: &Words, set: u8) -> Vec<Commit> {
    let one = |(n, (r, l)): (u64, (&CommitId, &BTreeSet<CommitId>))| {
        let mut id = [0xff; 32];
        for (d, s) in id.iter_mut().zip(n.to_be_bytes()) {
            *d = s;
        }
        if let Some(d) = id.last_mut() {
            *d = set;
        }
        Commit { id: CommitId(id), word: Some(Word { on: *on, names: CommitList::new(l.iter().copied()), against: vec![*r] }), parts: vec![], ..by.clone() }
    };
    (0u64..).zip(words).map(one).collect()
}

/// The commits of the standing lowerings of `e` after `k` that strike what needs `need` there, by which no word for `x` stands, into `out`.
/// `own`: the grant a self-revoke lowers.
fn strikers(l: &Look<'_>, e: E, need: Need, k: Key, own: Option<E>, x: &Asks<'_>, out: &mut BTreeSet<CommitId>) {
    for r in l.standing_since(e, k, need, own == Some(e), x) {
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
