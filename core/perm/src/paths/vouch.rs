//! What a node may vouch for (spec/validity.md §1.8): what fell to a lowering, and what of it would stand by a vouch.

use super::content::FactClass;
use super::judge::{Asks, Class};
use super::look::Look;
use super::parts::{giving, Key, Need, E};
use super::{Commit, Content, Delta, DeltaClass, CommitList, Part, PartKind, Paths, Store, Verdict};
use crate::types::WriteId;
use osis_base::{CommitId, Role, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// Per lowering's commit, commits to vouch for against it.
pub type Words = BTreeMap<CommitId, BTreeSet<CommitId>>;

impl<S: Store + Clone> Paths<S> {
    /// Per thing on which a part of held commit `c` does not count, the commits of the standing lowerings that a word for it
    /// would have to answer, none doing so: those whose list does not name it, and where one that does was itself struck, what
    /// struck that. A part with no role there but for the lowerings aside.
    pub fn fell_to(&self, c: &CommitId) -> BTreeMap<Tid, BTreeSet<CommitId>> {
        let l = self.look();
        let mut out: BTreeMap<Tid, BTreeSet<CommitId>> = BTreeMap::new();
        for (s, it) in self.acts_of(c).filter(|x| x.1.could) {
            for a in it.acts(s).filter(|&a| (a == giving(s) || it.takes()) && l.r.verdict(a) == Verdict::Falls) {
                let needs: Vec<(E, Need)> = self.parts.needs(a).collect();
                if needs.iter().all(|&(e, n)| l.r.has(l.p, &l, e, n, it.key.first())) {
                    strikers(&l, &needs, it.key.last(), it.leave.then_some(it.e), &it.asks(), out.entry(it.on).or_default());
                }
            }
        }
        for f in self.facts.store.of_commit(c, None).iter().filter_map(|id| self.facts.store.get(id)).filter(|f| f.well && self.parts.part(&f.id).is_none()) {
            let (class, roles): (Class, &[Role]) = match f.class {
                FactClass::Purge(_) => (Class::Asked, &[Role::Admin, Role::Write]),
                FactClass::Plain | FactClass::Role => (Class::Kept, std::slice::from_ref(&f.needs)),
                FactClass::Snapshot { .. } | FactClass::Vouch(_) => continue,
            };
            let names = self.facts.named_as(&f);
            for &role in roles.iter().filter(|&&r| !self.facts.by_path(&l, &f, r) && f.hops.iter().all(|h| l.has(h, r, f.pos))) {
                let needs: Vec<(E, Need)> = f.hops.iter().filter_map(|h| l.p.grant(&h.0, &h.1)).map(|e| (e, Need::Role(role))).collect();
                strikers(&l, &needs, f.pos, None, &Asks { names: &names, on: f.on, role, class }, out.entry(f.on).or_default());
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

    /// What of `words`, had it in time, the node writing `by` (a vouch of its own, whatever it names)
    /// vouches for unasked: as far as it would then count, where it does not now. A word that would open a fork or take down the
    /// vouch or its lowering is for people: then for no taking, and where the rest would, for nothing.
    pub fn vouching(&self, by: &Commit, mut words: Words) -> Words {
        let Some((at, PartKind::Delta(part))) = by.parts.first().map(|p| (p, &p.kind)) else { return Words::new() };
        let on = at.on;
        let forks = |p: &Paths<S>| -> BTreeSet<WriteId> { p.open.forks(&p.parts).into_iter().flat_map(|l| p.takings_in(l)).collect() };
        let was = forks(self);
        let took: Vec<WriteId> = words.keys().flat_map(|r| self.takings(r)).filter(|w| self.taken(w) == Some(true)).collect();
        while !words.is_empty() {
            // (IDs no commit has: what they are orders nothing)
            let vouches: Vec<Commit> = (0u64..).zip(&words).map(|(n, (r, l))| {
                let mut id = [0xff; 32];
                id[..8].copy_from_slice(&n.to_be_bytes());
                let kind = PartKind::Delta(Delta { class: DeltaClass::Vouch { of: *r, list: CommitList::new(l.iter().copied()) }, ..part.clone() });
                Commit { id: CommitId(id), parts: vec![Part { kind, ..at.clone() }], ..by.clone() }
            }).collect();
            let mut then = self.clone();
            then.add(&vouches);
            let sound = !(took.iter().any(|w| then.taken(w) != Some(true)) || vouches.iter().any(|v| then.content(&WriteId(v.id, 0)) != Some(Content::Valid))) && forks(&then).is_subset(&was);
            let n = words.values().map(BTreeSet::len).sum::<usize>();
            words.values_mut().for_each(|l| l.retain(|c| if sound { then.counts(c, &on) } else { self.takings(c).is_empty() }));
            if words.values().map(BTreeSet::len).sum::<usize>() == n {
                let gains = sound && words.values().flatten().any(|c| !self.counts(c, &on));
                return if gains { words } else { Words::new() };
            }
            words.retain(|_, l| !l.is_empty());
        }
        words
    }

}

/// The commits of the standing lowerings after `k` that strike what needs `needs`, by which no word for `x` stands, into `out`.
/// `own`: the grant a self-revoke lowers.
fn strikers(l: &Look<'_>, needs: &[(E, Need)], k: Key, own: Option<E>, x: &Asks<'_>, out: &mut BTreeSet<CommitId>) {
    for &(e, need) in needs {
        for r in l.standing_since(e, k, need, own == Some(e)) {
            let it = l.p.it(r);
            if !l.words(r, x).is_empty() || out.contains(&it.id.0) {
                continue;
            }
            if x.names.iter().any(|c| it.names(c)) {
                let hops: Vec<(E, Need)> = it.hops.iter().map(|&e| (e, Need::Role(x.role))).collect();
                strikers(l, &hops, it.key.last(), None, x, out);
            } else {
                out.insert(it.id.0);
            }
        }
    }
}
