//! Vouches (spec/validity.md §1.7, §1.8): worlds read by the rule of `loops` (`Judging::Spec`), for the stories and searches
//! of `tests`. A vouch is `Kind::Vouch`.

use super::*;
use loops::Judging;

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub w: World,
}

pub fn rules(how: Judging) -> Rules {
    Rules { judging: how, ..Rules::spec() }
}

/// A lowering made as an explicit write: what vouches are on.
pub fn removal(w: &World, i: Id) -> bool {
    w.lowers(i).is_some() && !w.leave(i) && !w.unlisted.contains(&i)
}
pub fn takes(w: &World, i: Id) -> bool {
    loops::takes(w, i)
}
#[cfg(test)]
fn list_of(w: &World, i: Id) -> Option<&Set> {
    match &w.commits[i].kind {
        Kind::Grant { frontier, .. } => Some(frontier),
        Kind::Vouch { list, .. } => Some(list),
        _ => None,
    }
}
#[cfg(test)]
fn names(w: &World, i: Id, x: Id) -> bool {
    list_of(w, i).is_some_and(|l| l.iter().any(|&c| w.cid(c) == w.cid(x)))
}
fn is_content(w: &World, i: Id) -> bool {
    matches!(w.commits[i].kind, Kind::Content)
}
pub fn key(w: &World, i: Id) -> Key {
    if w.grant_class(i) { w.key(i) } else { w.pos(i) }
}
/// The role a grant write leaves.
fn left(w: &World, i: Id) -> Role {
    match &w.commits[i].kind {
        Kind::Grant { role, .. } => *role,
        _ => Role::None,
    }
}
/// The removal a vouch is on.
pub fn on_removal(w: &World, v: Id) -> Option<Id> {
    match w.commits[v].kind {
        Kind::Vouch { removal, .. } => Some(removal),
        _ => None,
    }
}

/// What each act a node holds is read as.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// What each part gives and what it takes: whether it stands, and whether it is undecided. A delta's two are one.
    pub on: loops::Verdicts,
    /// The words that stand, by the commit that gives them and the act they are for (one for content, the vouch).
    pub words: BTreeSet<(Id, Id)>,
    /// The open forks, each its takings.
    pub forks: Vec<Vec<Id>>,
}

/// Reads what `held` holds under `trust`.
pub fn read(f: &Facts, how: Judging, held: &Set, trust: &Set) -> Reading {
    let (w, r, v) = (&f.w, rules(how), View { held: held.clone(), trust: trust.clone() });
    let mut on = loops::verdicts(w, &r, &v);
    if held.iter().any(|&i| is_content(w, i)) {
        let shown = judge(w, &r, &v);
        on.extend(held.iter().filter(|&&i| is_content(w, i)).map(|&i| (i, [(shown.valid.contains(&i), false); 2])));
    }
    Reading { on, words: loops::words(w, &r, &v), forks: loops::open_loops(w, &r, &v) }
}

/// The trust a user's choice of `r` leaves (spec/validity.md §5.2).
pub fn choose(f: &Facts, how: Judging, held: &Set, trust: &Set, r: Id) -> Set {
    loops::choose_loop(&f.w, &rules(how), &View { held: held.clone(), trust: trust.clone() }, r).trust
}

/// Whether each of `new` falls where the rest is read as `on`.
pub fn falls_by(f: &Facts, how: Judging, held: &Set, on: &Reading, new: &Set) -> bool {
    loops::falls_by(&f.w, &rules(how), held, &on.on, new)
}

/// Whether `trust` alone takes each of `new` down.
pub fn taken_by(f: &Facts, how: Judging, held: &Set, trust: &Set, new: &Set) -> bool {
    loops::taken_by(&f.w, &rules(how), held, trust, new)
}

impl Reading {
    pub fn gives(&self, i: Id) -> bool {
        self.on.get(&i).is_some_and(|x| x[0].0)
    }
    pub fn takes(&self, i: Id) -> bool {
        self.on.get(&i).is_some_and(|x| x[1].0)
    }
    pub fn any(&self, i: Id) -> bool {
        self.gives(i) || self.takes(i)
    }
    /// What a node trusts after this reading: the takings that stand.
    pub fn trust(&self, f: &Facts) -> Set {
        self.on.iter().filter(|(i, x)| x[1].0 && f.w.grant_class(**i) && takes(&f.w, **i)).map(|x| *x.0).collect()
    }
    /// The role grant `e` gives at `k`.
    pub fn role(&self, f: &Facts, e: Grant, k: Key) -> Role {
        let w = &f.w;
        let sets = |r: Id| w.sets(r) == Some(e) && w.key(r) < k;
        if !w.made(e.0, k, self.on.keys().copied()) || self.on.keys().any(|&r| w.closes(r) == Some(e.0) && self.takes(r) && w.commits[r].ts < k.0) {
            return Role::None;
        }
        let after = |g: Option<Id>, had: Role| self.on.keys().filter(|&&r| sets(r) && takes(w, r) && self.takes(r) && g.is_none_or(|g| w.key(g) < w.key(r))).map(|&r| left(w, r)).fold(had, Role::min);
        let given = self.on.keys().filter(|&&g| sets(g) && !w.leave(g) && self.gives(g)).map(|&g| after(Some(g), left(w, g)));
        given.chain(w.is_record(e).then(|| after(None, Role::Admin))).max().unwrap_or(Role::None)
    }
    /// The role `who` has at `on` along `path` at `k`.
    pub fn along(&self, f: &Facts, who: Thing, path: &[Thing], on: Thing, k: Key) -> Role {
        let all: Vec<Thing> = std::iter::once(who).chain(path.iter().copied()).chain([on]).collect();
        all.windows(2).map(|p| self.role(f, (p[0], p[1]), k)).min().unwrap()
    }
    pub fn now(&self, f: &Facts, who: Thing, on: Thing) -> Role {
        self.role(f, (who, on), (u32::MAX, 0, 0))
    }
}

impl Facts {
    pub fn all(&self) -> Set {
        (0..self.w.commits.len()).collect()
    }
    pub fn vouch(&mut self, by: Thing, ts: u32, path: &[Thing], on: Thing, r: Id, list: &[Id]) -> Id {
        self.w.vouch(by, ts, path, on, r, list)
    }
}

#[cfg(test)]
mod tests;
