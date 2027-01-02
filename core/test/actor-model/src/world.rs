//! Commits and successions, what they name, and the lines of an actor's keys.
use crate::Role;
use std::collections::BTreeSet;

pub type Id = usize;
pub type Set = BTreeSet<Id>;
/// The first actors are people's own, freestanding: person p acts by actor p. The rest are owned, each by a thing.
pub type Actor = usize;
pub type Person = usize;
pub type Thing = usize;
/// An actor's first key set. Any other goes by the succession that gave it.
pub const FIRST: Id = Id::MAX;

/// The rules, each to be left out by itself (README.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// 1: a commit is asked about the line of the ends gone by, not about every succession held.
    Line,
    /// 1: of rivals a node goes on with what it went by first.
    Before,
    /// 1: a write succession asks nothing of what the admin key signed.
    Level,
    /// 7: what was had before a succession is kept, what comes after it is left out.
    Side,
    /// 6: its sides are asked last, for what no reason settles.
    Last,
    /// 3: a fork of commits by replaced keys is shown.
    Shown,
    /// A snapshot takes in nothing unvouched that came after the date of a succession.
    Guard,
    /// 2: an actor's word for its own commits, signed with its new keys, takes no role.
    Mine,
    /// 5: a grant is to the keys that its writer went by, and to what comes of them.
    Known,
    /// 7: a side begins with a role, after a complete pass. What came before came together.
    Began,
    /// 6: each act of a fork is asked by itself.
    Apart,
    /// 8: who makes a succession says what it had by its own order, whatever its clock says.
    Order,
    /// 2: a lowering's list speaks against each succession of who it lowers that it does not name.
    Immune,
    /// 2: a vouch says what it is against.
    Against,
    /// 8: a node vouches only for what it had in time, by the date and the coming of the change.
    InTime,
    /// 8: behind the author, a node vouches for what somebody still in wrote, whenever it came.
    Inner,
    /// A role commit waits for the role commits it names.
    Wait,
    /// 3: an answer ends what it does not name.
    Answer,
    /// 3: only the actor itself answers.
    Alone,
    /// 3: an answer rests on the actor's role.
    Rests,
    /// 8: only a node that had the thing before the succession answers.
    Had,
    /// 6: a node with a role on one side only takes that side.
    Newcomer,
    /// Keys: an end sealed to somebody out although who made it had heard of that is another side's.
    Aside,
    /// Keys: that holds for as long as that fork lasts, and no longer.
    Lasts,
    /// Keys: an end made by somebody out is replaced, where a node holds its keys.
    Replace,
    /// Keys: who made an end and hears that they are out seals it to those who are in.
    Hands,
    /// Keys: a seed is sealed to good keys only.
    Sound,
    /// Keys: who is not behind an actor seals to the keys that the grant to it is to.
    ToKeys,
    /// Keys: with a key that is due go all that lead to it.
    Whole,
    /// Keys: of several good ends, the one that will stay counts as the end before the others are joined to it.
    Stay,
    /// Keys: a seed of older keys goes to new ones only once others could answer these.
    Answered,
    /// Keys: who was left out stays so until what that was for is over.
    Left,
    /// Keys: an end that does not open to who is to have it is to them as one made by who is out.
    Kept,
    /// Keys: who is behind an actor says of a succession, made by keys of its since replaced, that who made it is in.
    Upheld,
    /// Keys: a seed is sealed to all current keys of an actor together.
    Together,
    /// A thing read by itself is read with all that is behind the actors on it, and on these things, and so on.
    Deep,
    /// A deputized grant gives as an admin's does, up to what it may.
    Deputy,
    /// Content counts by who wrote it, whatever became of the key that it is under.
    Under,
    /// Data keys: who opens one under which something counts tells it to those of their side who do not.
    Tell,
    /// Writers: signed with a key of each end held.
    Each,
}

pub const RULES: [Rule; 40] = {
    use Rule::*;
    [Mine, Known, Began, Apart, Order, Line, Before, Level, Side, Last, Shown, Guard, Immune, Against, InTime, Inner, Wait, Answer, Alone, Rests, Had, Newcomer, Aside, Lasts, Replace, Hands, Sound, ToKeys, Whole, Stay, Answered, Left, Kept, Upheld, Together, Deep, Deputy, Under, Tell, Each]
};

/// What a grant lets its actor grant others, up to its own role: nothing; with nothing; with anything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Deputy { #[default] None, Limited, Viral }
/// What an act needs of the grant that it rests on.
pub type Need = (Role, Deputy);

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Give(Actor, Role),
    /// The role it leaves. Its list is what it names.
    Lower(Actor, Role),
    /// Names, and the succession it answers.
    Vouch(Option<Id>),
    /// Asks that others' data be deleted.
    Purge,
    Text,
    /// Content that carries other content.
    Snapshot(Set),
    /// Nothing but seals.
    Seal,
    /// A succession: the sets it replaces, and at which level.
    Next(Set, Role),
}
/// One step of the path that says who wrote a commit, to those behind the step before it: an actor, and its key sets that signed.
pub type Step = (Actor, Set);
/// A seed of actor `of`'s set `set`, for the levels up to `role`, sealed to the keys `ends` of actor `to`.
/// Where that is less than `had`, the role that whoever wrote it took `to` to have, its keys were the reason.
#[derive(Clone, Debug, PartialEq)]
pub struct Seal { pub of: Actor, pub set: Id, pub role: Role, pub had: Role, pub to: Actor, pub ends: Set }

#[derive(Clone, Debug)]
pub struct Commit {
    /// A succession of an actor is on the thing behind it.
    pub on: Thing,
    pub author: Actor,
    /// The key sets that signed it, with their key of level `level`.
    pub keys: Set,
    pub level: Role,
    pub ts: u64,
    pub kind: Kind,
    /// What it names: role commits, purge requests and successions; and content.
    pub roles: Set,
    pub content: Set,
    /// A vouch: what it speaks against. A succession: the lowerings that who made it had heard of. A grant: the successions of its actor that its writer went by.
    pub against: Set,
    /// From the author inwards, to the writer's own actor.
    pub path: Vec<Step>,
    pub seals: Vec<Seal>,
    /// A grant or a lowering: what it lets or leaves grant.
    pub deputy: Deputy,
    /// A grant: whether it gives what was written before.
    pub history: bool,
    /// Content: the role commit whose data key it is under; none: the thing's first. A succession: the one of those it replaces whose keys it leaves as they are; none: it gives new ones.
    pub under: Option<Id>,
    /// The data keys that it tells an actor: of these role commits, or the first.
    pub tells: Vec<(Option<Id>, Actor)>,
    /// Who made it, which no reader knows.
    pub by: Person,
}

#[derive(Clone, Debug, Default)]
pub struct World {
    /// Of each thing, the actor it was minted with.
    pub mint: Vec<Actor>,
    /// The thing behind each actor.
    pub behind: Vec<Option<Thing>>,
    pub commits: Vec<Commit>,
    pub off: Vec<Rule>,
    /// Seals that somebody who lies made to open nothing: of a commit, those to an actor. That actor alone can tell.
    pub junk: BTreeSet<(Id, Actor)>,
}

impl World {
    pub fn on(&self, r: Rule) -> bool { !self.off.contains(&r) }
    /// Order of role commits.
    pub fn key(&self, c: Id) -> (u64, Id) { (self.commits[c].ts, c) }
    pub fn is_next(&self, c: Id) -> bool { matches!(self.commits[c].kind, Kind::Next(..)) }
    pub fn is_content(&self, c: Id) -> bool { matches!(self.commits[c].kind, Kind::Text | Kind::Snapshot(_)) }
    /// A lowering of its author's own grant.
    pub fn leaves(&self, c: Id) -> bool { matches!(self.commits[c].kind, Kind::Lower(a, _) if a == self.commits[c].author) }
    /// The role it takes to vouch for a commit, and to end it: for a vouch, that of the key it is signed with, as it speaks for no more than that.
    pub fn need(&self, c: Id) -> Role { match self.commits[c].kind { Kind::Text | Kind::Snapshot(_) => Role::Write, Kind::Vouch(_) | Kind::Seal => self.commits[c].level, _ => Role::Admin } }
    /// What a grant below admin needs, of somebody who is no admin: a grant that lets grant it.
    pub fn as_deputy(&self, c: Id) -> Option<Need> {
        let com = &self.commits[c];
        match com.kind { Kind::Give(_, l) if l < Role::Admin => Some((l, if com.deputy == Deputy::None { Deputy::Limited } else { Deputy::Viral })), _ => None }
    }
    /// The same where `by`'s own word is asked: of its leave, any role.
    pub fn need_of(&self, c: Id, by: Actor) -> Role { if self.leaves(c) && self.commits[c].author == by { Role::Sync } else { self.need(c) } }
    /// What a commit cannot be judged without: the keys that signed it, and the role commits it names; for a succession, those that made it due.
    pub fn waits(&self, c: Id) -> Set {
        let com = &self.commits[c];
        let named = com.roles.iter().filter(|_| self.on(Rule::Wait));
        let of: &Set = match &com.kind { Kind::Next(l, _) => l, _ => &com.keys };
        let named = named.chain(com.against.iter().filter(|_| matches!(com.kind, Kind::Next(..) | Kind::Give(..))));
        named.chain(of).copied().chain(match com.kind { Kind::Vouch(s) => s, _ => None }).filter(|&x| x != FIRST).collect()
    }

    // ---- Key sets ----
    /// A set, and all it came of.
    pub fn line(&self, l: impl IntoIterator<Item = Id>) -> Set {
        let (mut out, mut todo) = (Set::new(), l.into_iter().collect::<Vec<_>>());
        while let Some(s) = todo.pop() {
            if out.insert(s) && s != FIRST { if let Kind::Next(l, _) = &self.commits[s].kind { todo.extend(l); } }
        }
        out
    }
    /// The admin set that a set is of; and the one whose key for write it has.
    pub fn admin_set(&self, s: Id) -> Id { self.key_of(s, Role::Admin) }
    pub fn key_of(&self, mut s: Id, level: Role) -> Id {
        while s != FIRST { match &self.commits[s].kind { _ if self.stays(s).is_some() => s = self.stays(s).unwrap(), Kind::Next(l, r) if *r < level => s = *l.first().unwrap(), _ => break } }
        s
    }
    /// The succession that says whom the key of this level of a set was given to: the one that gave it, or a later join.
    pub fn says_of(&self, mut s: Id, level: Role) -> Id {
        while s != FIRST { match &self.commits[s].kind { Kind::Next(l, r) if *r < level && self.stays(s).is_none() => s = *l.first().unwrap(), _ => break } }
        s
    }
    /// Of a join, the end whose keys it leaves as they are.
    pub fn stays(&self, s: Id) -> Option<Id> { if s != FIRST && self.is_next(s) { self.commits[s].under } else { None } }
    /// The sets whose keys these came of: of a join, those of the end that stays alone.
    fn key_line(&self, l: impl IntoIterator<Item = Id>) -> Set {
        let (mut out, mut todo) = (Set::new(), l.into_iter().collect::<Vec<_>>());
        while let Some(s) = todo.pop() { if out.insert(s) && s != FIRST { match self.stays(s) { Some(k) => todo.push(k), None => if let Kind::Next(l, _) = &self.commits[s].kind { todo.extend(l); } } } }
        out
    }
    /// The ends of an actor's keys that whoever holds `held` comes to, and the successions on their lines, `pick` choosing among rivals.
    pub fn ends(&self, a: Actor, held: &Set, pick: &dyn Fn(Vec<Id>) -> Vec<Id>) -> (Set, Set) {
        let (mut ends, mut way, mut todo) = (Set::new(), Set::new(), vec![FIRST]);
        while let Some(s) = todo.pop() {
            let line = self.line([s]);
            let over = |admin: bool| -> Vec<Id> {
                held.iter().copied().filter(|&n| self.commits[n].author == a && !line.contains(&n) && match &self.commits[n].kind {
                    // (a join is over the ends that it names, as two of them may leave each other's as they are)
                    Kind::Next(l, r) if self.stays(n).is_some() => admin == (*r == Role::Admin) && l.contains(&s),
                    Kind::Next(l, Role::Admin) => admin && l.iter().any(|&x| self.admin_set(x) == self.admin_set(s)),
                    Kind::Next(l, _) => !admin && l.contains(&s),
                    _ => false,
                }).collect()
            };
            let mut next = pick(over(true));
            if next.is_empty() { next = pick(over(false)); }
            if next.is_empty() { ends.insert(s); }
            for n in next { if way.insert(n) { todo.push(n); } }
        }
        let line = self.line(ends.iter().copied()).into_iter().filter(|&s| s != FIRST).collect();
        (ends, line)
    }
    /// Whether succession `s` replaced a key that commit `c` is signed with, or one that this came of.
    pub fn replaces(&self, s: Id, c: Id) -> bool {
        let com = &self.commits[c];
        let Kind::Next(l, level) = &self.commits[s].kind else { return false };
        if self.line(com.keys.iter().copied()).contains(&s) { return false; }
        let line = self.key_line(com.keys.iter().copied());
        // (a join replaces all keys but those that stay)
        let over = |level: Role| l.iter().filter(|&&x| self.stays(s).is_none_or(|k| self.key_of(x, level) != self.key_of(k, level))).any(|&x| line.iter().any(|&y| self.key_of(x, level) == self.key_of(y, level)));
        match level {
            Role::Admin => over(Role::Admin),
            Role::Write => (com.level < Role::Admin || !self.on(Rule::Level)) && over(Role::Write),
            _ => false,
        }
    }

    /// Whether one of these sets has the same key of this level as one of those.
    pub fn share(&self, a: &Set, b: &Set, level: Role) -> bool { a.iter().any(|&x| b.iter().any(|&y| self.key_of(x, level) == self.key_of(y, level))) }

    // ---- Names ----
    /// Whether `w` names `c`.
    pub fn names(&self, w: Id, c: Id) -> bool {
        let com = &self.commits[w];
        if com.roles.contains(&c) { return !self.is_content(c); }
        com.content.contains(&c) && (self.is_content(c) || !self.on(Rule::Wait))
    }
    /// Whether a name by `w` for `c` against `x` is the word of its author for its own: about a succession, and no other kind of theirs says anything of that.
    pub fn is_mine(&self, w: Id, c: Id, x: Id) -> bool { self.on(Rule::Mine) && self.is_next(x) && self.commits[w].author == self.commits[c].author }
    /// The successions that this grant names and that replaced the keys of `c`, or what these came of: its actor signed `c` with keys older than those, or with a rival of them.
    pub fn known_to(&self, g: Id, c: Id) -> Set { if self.is_to(g, &self.commits[c].keys) { return Set::new(); } self.commits[g].against.iter().copied().filter(|&s| self.on(Rule::Known) && self.commits[s].author == self.commits[c].author && self.replaces(s, c)).collect() }
    /// Whether `w` names `c` against `x`, a succession or a lowering.
    pub fn speaks(&self, w: Id, c: Id, x: Id) -> bool {
        let (com, of) = (&self.commits[w], &self.commits[x]);
        w != c && self.names(w, c) && match com.kind {
            Kind::Vouch(_) if self.is_mine(w, c, x) => com.level >= self.commits[c].level && self.line(com.keys.iter().copied()).contains(&x),
            Kind::Vouch(_) => com.against.contains(&x) || !self.on(Rule::Against),
            // (by another admin, against the successions it does not name; what it says against itself needs no word)
            Kind::Lower(a, _) => self.on(Rule::Immune) && self.is_next(x) && of.author == a && com.author != a && self.commits[c].author == a && !com.roles.contains(&x),
            _ => false,
        }
    }
    /// Whether a grant is to its actor by these of its keys: they came of an end that its writer went by; or that was the actor's first.
    pub fn is_to(&self, g: Id, keys: &Set) -> bool {
        let Kind::Give(a, _) = self.commits[g].kind else { return false };
        let named: Set = self.commits[g].against.iter().copied().filter(|&s| self.commits[s].author == a).collect();
        let line = self.line(keys.iter().copied());
        // (of what it names, those that none other of it came of)
        !self.on(Rule::Known) || named.is_empty() || named.iter().any(|&s| line.contains(&s) && !named.iter().any(|&x| x != s && self.line([x]).contains(&s)))
    }
    /// The succession that `v` answers: one of its author's own, signed with the keys that it gave or later ones.
    pub fn answers(&self, v: Id) -> Option<(Actor, Id)> {
        let com = &self.commits[v];
        let Kind::Vouch(Some(s)) = com.kind else { return None };
        let a = self.commits[s].author;
        (if a == com.author { self.line(com.keys.iter().copied()).contains(&s) } else { !self.on(Rule::Alone) }).then_some((a, s))
    }
}
