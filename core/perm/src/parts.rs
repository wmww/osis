//! The grant writes and words held, as acts on interned grants (spec/validity.md §1.1, §1.3): what each part gives and
//! takes, what it needs of its author's grant, whose it is, and what lists and words name. Which stand is `judge`'s.

use crate::actors::{Actors, Rivals};
use crate::auth::Auth;
use crate::judge::{Asks, Class};
use crate::types::{mark, signed_at, Commit, CommitList, Delta, DeltaClass, Grant, PartKind, WriteId};
use osis_base::flat::{Map, Set, SetMap};
use osis_base::{ActorId, ActorKeyId, CommitId, Role, SuccessionId, Tid, Ts};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A grant (actor, target), interned.
pub(super) type E = u32;
/// A part, by its place in `Parts::items`.
pub(super) type Slot = u32;
/// A role; `None` is no role.
pub(super) type Lvl = Option<Role>;
/// An act: what part `act / 2` gives or, where odd, what it takes. A self-revoke gives nothing: its even one is what it takes of its
/// author's acts (spec/validity.md §1.4), the odd one that its grant ends.
pub(super) type Act = u32;

pub(super) const ADMIN: Lvl = Some(Role::Admin);

pub(super) fn slot(a: Act) -> Slot {
    a / 2
}
pub(super) fn giving(s: Slot) -> Act {
    s * 2
}
pub(super) fn taking(s: Slot) -> Act {
    s * 2 + 1
}

/// A part's key (spec/validity.md §1.2), then its place in its commit, which orders nothing.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Key {
    pub ts: Ts,
    pub author: ActorId,
    pub commit: CommitId,
    pub part: u32,
}

impl Key {
    /// The start of `ts` (spec/validity.md §2.1 Position): before every part at that `ts`.
    pub fn start(ts: Ts) -> Key {
        Key { ts, author: ActorId::from_bytes([0; 32]), commit: CommitId([0; 32]), part: 0 }
    }
    /// Before every part of its commit.
    pub(super) fn first(self) -> Key {
        Key { part: 0, ..self }
    }
    /// After every part of its commit.
    pub(super) fn last(self) -> Key {
        Key { part: u32::MAX, ..self }
    }
}

/// Before every part.
pub(super) const FIRST: Key = Key { ts: Ts::ZERO, author: ActorId::from_bytes([0; 32]), commit: CommitId([0; 32]), part: 0 };
/// After every part.
pub(super) const END: Key = Key { ts: Ts::MAX, author: ActorId::from_bytes([0xff; 32]), commit: CommitId([0xff; 32]), part: u32::MAX };

/// What an act needs of one grant it rests on (spec/validity.md §1.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Need {
    /// That it give a role.
    Role(Role),
    /// That it give this one or more with may-grant.
    Flag(Role),
    /// That it give more than this, or more with may-grant (a self-revoke's, of the grant it lowers).
    Above(Lvl, Lvl),
    /// Of no grant: an answer stands by words (spec/actors.md §5.3).
    Words,
}

impl Need {
    /// A self-revoke's need of the grant it lowers to `v`.
    pub(super) fn left(v: Option<&Grant>) -> Need {
        let (role, flag) = levels(v);
        Need::Above(role, flag)
    }
    pub(super) fn met(self, (role, flag): (Lvl, Lvl)) -> bool {
        match self {
            Need::Role(r) => role >= Some(r),
            Need::Flag(r) => flag >= Some(r),
            Need::Above(r, g) => role > r || flag > g,
            Need::Words => false,
        }
    }
}

/// What a value gives, and what it gives with may-grant.
pub(super) fn levels(v: Option<&Grant>) -> (Lvl, Lvl) {
    (v.map(|v| v.role), v.filter(|v| v.may_grant).map(|v| v.role))
}
/// The same of a record grant.
pub(super) const RECORD: (Lvl, Lvl) = (ADMIN, None);

/// One way an act may stand (spec/validity.md §1.3).
#[derive(Clone, Copy)]
pub(super) struct Ground {
    /// What it needs of its author's grant, and at which level it is to be its author's.
    pub need: Need,
    pub level: Role,
    /// What the date of a succession needs to take it: `need`, but any role for a self-revoke.
    pub dated: Need,
    /// As a may-grant grant.
    pub adds: bool,
}

impl Ground {
    fn of(need: Need, level: Role) -> Ground {
        Ground { need, level, dated: need, adds: false }
    }
    /// Those of a giving of `r`: as an admin's and, below admin, as a may-grant grant.
    pub fn giving(r: Role) -> [Option<Ground>; 2] {
        [Some(Ground::of(Need::Role(Role::Admin), Role::Admin)), (r < Role::Admin).then_some(Ground { adds: true, ..Ground::of(Need::Flag(r), Role::Write) })]
    }
}

/// What succession `by` takes on a thing by its date: what its actor did there that came after that and before the
/// succession, and needed `need` of the actor's grant (spec/actors.md §4.2), an act resting on that grant. Or, by `Need::Words`, that it is
/// answered there for acts: that nothing counts any more by having come in time. (For content, which nothing rests on, both are asked anew.)
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Dated {
    pub by: SuccessionId,
    pub on: Tid,
    pub need: Need,
}

impl Dated {
    /// No commit has it: the succession is on no thing.
    pub fn id(&self) -> WriteId {
        let mut b = b"osis perm dated".to_vec();
        b.extend(self.by.0);
        b.extend(self.on.as_bytes());
        let n = match self.need {
            Need::Role(r) => r as u32,
            Need::Flag(r) => 8 + r as u32,
            Need::Above(..) => 16,
            Need::Words => 32,
        };
        WriteId(CommitId(osis_base::hash::hash(&b)), n)
    }
}

/// A grant write, a commit's words, or what a succession takes (`Dated`).
#[derive(Clone)]
pub(super) struct Item {
    pub key: Key,
    pub id: WriteId,
    pub author: ActorId,
    pub signed: Arc<[ActorKeyId]>,
    pub received: u64,
    pub on: Tid,
    /// The grant it is on (words: none).
    pub e: E,
    pub value: Option<Grant>,
    /// A lowering's list, or what words name.
    pub list: Option<CommitList>,
    /// Of words, what they are against. They have no act, and their key is the start of their `ts`.
    pub against: Option<Arc<[CommitId]>>,
    /// Its author's grant.
    pub by: E,
    /// Its commit sets no grant twice.
    pub well: bool,
    /// An actor's write on its own grant: a self-revoke.
    pub leave: bool,
    /// Whose it is, asked at write and admin.
    pub auth: [Auth; 2],
    /// It could have applied (`could`): else it is read as not held.
    pub could: bool,
    /// What a succession takes by its date: it is on no grant.
    pub dated: Option<Dated>,
    /// Those that may take this one.
    pub under: Vec<Slot>,
}

/// Who asks what a grant gives: by its commit a list may name it, and self-revokes with one list are as one (spec/validity.md §1.4).
#[derive(Clone, Copy, Default)]
pub(super) struct Who<'a> {
    pub commit: Option<&'a CommitId>,
    pub leaves: Option<&'a CommitList>,
}

/// A commit's words, by their `WriteId` index.
pub(super) const WORDS: u32 = u32::MAX;

impl Item {
    fn nil() -> Item {
        let none = ActorId::NONE;
        Item { key: FIRST, id: WriteId(CommitId([0; 32]), 0), author: none, signed: Arc::new([]), received: 0, on: Tid::from_bytes([0; 24]), e: E::MAX, value: None, list: None, against: None, by: E::MAX, well: false, leave: false, auth: Default::default(), could: false, dated: None, under: vec![] }
    }
    /// Whether it is no grant write.
    pub fn idle(&self) -> bool {
        self.against.is_some() || self.dated.is_some()
    }
    /// Whether it is an answer.
    pub fn answer(&self) -> bool {
        self.dated.is_some_and(|d| d.need == Need::Words)
    }
    /// What its value gives, and what it gives with may-grant.
    pub fn after(&self) -> (Lvl, Lvl) {
        levels(self.value.as_ref())
    }
    /// The role it gives, where it holds a giving.
    pub fn gives(&self) -> Lvl {
        if self.idle() || self.leave { None } else { self.after().0 }
    }
    /// A lowering (spec/validity.md §1.1), a self-revoke among them.
    pub fn lowering(&self) -> bool {
        !self.idle() && self.list.is_some() && (self.leave || self.after() < (ADMIN, ADMIN))
    }
    /// Whether it holds a taking.
    pub fn takes(&self) -> bool {
        self.lowering() || self.dated.is_some()
    }
    /// Its acts.
    pub fn acts(&self, s: Slot) -> impl Iterator<Item = Act> + use<> {
        let on = self.well && self.could && self.against.is_none();
        let g = on && (self.gives().is_some() || self.leave && self.lowering());
        let t = on && self.takes();
        g.then_some(giving(s)).into_iter().chain(t.then_some(taking(s)))
    }
    /// Whose it is, asked at `l`.
    pub fn auth(&self, l: Role) -> &Auth {
        let [write, admin] = &self.auth;
        if l == Role::Admin { admin } else { write }
    }
    pub fn names(&self, c: &CommitId) -> bool {
        self.list.as_ref().is_some_and(|l| l.covers(c))
    }
    /// What a word for its acts is asked for.
    pub fn asks(&self) -> Asks<'_> {
        if self.dated.is_some() {
            return Asks { names: std::slice::from_ref(&self.key.commit), on: self.on, role: Role::Admin, class: Class::Asked, author: self.author, ts: self.key.ts, other: Role::Admin };
        }
        Asks { names: std::slice::from_ref(&self.id.0), on: self.on, role: Role::Admin, class: if self.idle() { Class::Listed } else { Class::Asked }, author: self.author, ts: self.key.ts, other: Role::Admin }
    }
    /// Who asks what a grant gives, for a self-revoke of it.
    pub fn who(&self) -> Who<'_> {
        Who { commit: Some(if self.dated.is_some() { &self.key.commit } else { &self.id.0 }), leaves: self.list.as_ref().filter(|_| self.leave) }
    }
    /// Whether it gives words (spec/actors.md §5): a lowering with a list, or a commit's own.
    pub fn speaks(&self) -> bool {
        self.lowering() || self.against.is_some()
    }
}

#[derive(Clone)]
pub(super) struct GrantInfo {
    /// (actor, target).
    pub name: (ActorId, Tid),
    pub record: bool,
    /// The held parts on it, and those of its actor on its target.
    pub on: Set<(Key, Slot)>,
    pub resting: Set<(Key, Slot)>,
    /// Those on it that could have applied and put a value.
    pub could: Set<(Key, Slot)>,
}

/// What an update moved, for `Reading::update`.
#[derive(Clone, Default)]
pub(super) struct Due {
    /// The parts to read again as could have applied, and the grants whose writes came or went as such.
    pub could: BTreeSet<(Key, Slot)>,
    pub coulds: BTreeSet<E>,
    /// The acts that came, those that went, and those whose reasons moved otherwise.
    pub new: BTreeSet<Act>,
    pub gone: BTreeMap<Act, (E, Key)>,
    pub moved: BTreeSet<Act>,
    /// The grants whose record moved.
    pub records: BTreeSet<E>,
}

/// The parts held. Persistent: a clone is a pointer copy.
#[derive(Clone)]
pub(super) struct Parts {
    /// Each thing's mint admin: it has admin from the start.
    pub records: Map<Tid, ActorId>,
    pub actors: Actors,
    /// Commits read as their authors' whatever signed them.
    pub forced: Set<CommitId>,
    pub grants: Tab<GrantInfo>,
    pub grant_ids: Map<(ActorId, Tid), E>,
    /// Per thing, the grants on it that are interned.
    pub on_thing: SetMap<Tid, E>,
    pub items: Tab<Item>,
    free: imbl::Vector<Slot>,
    freed: Vec<Slot>,
    pub ids: Map<WriteId, Slot>,
    /// What successions take by their dates of the parts held, by succession, and the parts each may take.
    pub dated: Map<Dated, Slot>,
    /// Nothing is answered, whoever speaks (`unanswer`).
    pub deaf: bool,
    pub dated_by: SetMap<SuccessionId, Slot>,
    taking_of: SetMap<Slot, Slot>,
    pub commits: Map<CommitId, Arc<Vec<Slot>>>,
    /// The held parts of each actor, by the keys that signed them.
    by_key: SetMap<(ActorId, ActorKeyId), Slot>,
    /// Per commit, the held parts whose list names it; and per commit of a lowering or succession and commit named, the words.
    pub named: SetMap<CommitId, Slot>,
    pub vouched: SetMap<(CommitId, CommitId), Slot>,
    /// Per succession and thing, the words against it there.
    pub against: SetMap<(SuccessionId, Tid), Slot>,
    /// The held commits whose words are asked for as other words fall: with a grant write, words or a purge request.
    asking: Set<CommitId>,
    /// Those each part that speaks names.
    speaks: SetMap<Slot, CommitId>,
    /// The parts that could have applied and are their author's by no word at no level alone (`Parts::had_in_time`).
    pub doubt: Set<Slot>,
    pub due: Due,
}

impl Parts {
    pub fn new() -> Parts {
        let nil = GrantInfo { name: (ActorId::NONE, Tid::from_bytes([0; 24])), record: false, on: Set::new(), resting: Set::new(), could: Set::new() };
        Parts { records: Map::new(), actors: Actors::default(), forced: Set::new(), grants: Tab::new(nil), grant_ids: Map::new(), on_thing: SetMap::default(), items: Tab::new(Item::nil()), free: imbl::Vector::new(), freed: vec![], ids: Map::new(), dated: Map::new(), deaf: false, dated_by: SetMap::default(), taking_of: SetMap::default(), commits: Map::new(), by_key: SetMap::default(), named: SetMap::default(), vouched: SetMap::default(), against: SetMap::default(), asking: Set::new(), speaks: SetMap::default(), doubt: Set::new(), due: Due::default() }
    }

    pub fn is_record(&self, (actor, target): &(ActorId, Tid)) -> bool {
        self.records.get(target) == Some(actor)
    }

    pub fn intern(&mut self, name: (ActorId, Tid)) -> E {
        if let Some(&e) = self.grant_ids.get(&name) {
            return e;
        }
        let e = self.grants.len();
        let record = self.is_record(&name);
        self.grants.push(GrantInfo { name, record, ..self.grants.nil.clone() });
        self.grant_ids.insert(name, e);
        self.on_thing.insert(name.1, e);
        e
    }

    /// Starts an update.
    pub fn begin(&mut self) {
        self.due = Due::default();
        self.free.extend(self.freed.drain(..));
    }

    /// Thing `t`'s mint admin (`None`: its record went).
    pub fn set_record(&mut self, t: Tid, admin: Option<ActorId>) {
        let was = self.records.get(&t).copied();
        if was == admin {
            return;
        }
        match admin {
            Some(a) => self.records.insert(t, a),
            None => self.records.remove(&t),
        };
        for a in was.into_iter().chain(admin) {
            let e = self.intern((a, t));
            self.grants[e].record = admin == Some(a);
            self.due.records.insert(e);
            self.due_on(e);
            self.move_resting(e, FIRST);
        }
    }

    /// The parts signed with one of `keys`.
    pub fn signed(&self, keys: &BTreeMap<(ActorId, ActorKeyId), u64>) -> BTreeSet<Slot> {
        keys.keys().flat_map(|k| self.by_key.of(k).iter().copied().collect::<Vec<_>>()).collect()
    }

    /// The parts signed with one of `keys`, and those of `commits`, are read again as to whose they are.
    pub fn sign_again(&mut self, keys: &BTreeMap<(ActorId, ActorKeyId), u64>, commits: &BTreeSet<CommitId>) {
        let mut of = self.signed(keys);
        of.extend(commits.iter().filter_map(|c| self.commits.get(c)).flat_map(|v| v.iter().copied()));
        for s in of {
            let it = self.it(s);
            let (k, was, acts) = (it.key, it.auth.clone(), it.acts(s).collect::<Vec<Act>>());
            let auth = self.auths(&it.id.0, &it.author, &it.signed);
            self.due.could.insert((k, s));
            if auth != was {
                let was = self.had_in_time(s);
                self.items[s].auth = auth;
                self.follow_dated(s, true);
                // (one that came in time, and still did, against what nobody speaks against reads as it did)
                if !(was && self.had_in_time(s)) {
                    self.due.moved.extend(acts);
                    self.move_spoken(s);
                }
            }
        }
    }

    /// Moves the actors, `f` told of a succession whether somebody speaks against it on some thing.
    pub fn move_actors<T>(&mut self, f: impl FnOnce(&mut Actors, &dyn Fn(&SuccessionId) -> bool) -> T) -> T {
        let Parts { actors, against, .. } = self;
        f(actors, &|s| against.range((*s, Tid::from_bytes([0; 24]))..).next().is_some_and(|x| x.0.0 == *s))
    }

    /// What of its author's grant is needed by what a succession's date may take of `it`, at each level it is asked at.
    fn dated_needs(it: &Item) -> Vec<(Role, Need)> {
        if it.against.is_some() {
            // (what it speaks for may be any act, or content)
            let content = [Role::Read, Role::Write, Role::Admin].map(|r| (signed_at(r), Need::Role(r)));
            let adds = [Role::Sync, Role::Read, Role::Write].map(|r| (Role::Write, Need::Flag(r)));
            return content.into_iter().chain(adds).chain([(Role::Admin, Need::Role(Role::Sync))]).collect();
        }
        let gives = it.gives().into_iter().flat_map(Ground::giving).flatten().map(|g| (g.level, g.dated));
        let takes = it.leave.then_some((Role::Admin, Need::Role(Role::Sync))).or(it.lowering().then_some((Role::Admin, Need::Role(Role::Admin))));
        gives.chain(takes).collect()
    }

    /// The acts by which successions may take part `s` by their dates: made where the first part needs one, gone with the last.
    fn follow_dated(&mut self, s: Slot, held: bool) {
        let it = self.it(s);
        let (on, was) = (it.on, it.under.clone());
        let of = |(l, need): (Role, Need)| it.auth(l).dated(it.received).into_iter().map(move |by| Dated { by, on, need });
        let answers = [Role::Write, Role::Admin].into_iter().flat_map(|l| it.auth(l).before(it.received)).map(|by| Dated { by, on, need: Need::Words });
        // (words ask for the answer they may be, whether or not anything came in time)
        let said = it.against.iter().flat_map(|a| a.iter()).map(|c| SuccessionId(c.0)).filter(|by| self.actors.holds(by)).map(|by| Dated { by, on, need: Need::Words });
        let answers = answers.chain(said);
        let want: BTreeSet<Dated> = if held { Self::dated_needs(it).into_iter().flat_map(of).chain(answers).collect() } else { BTreeSet::new() };
        let now: Vec<Slot> = want.into_iter().filter_map(|d| self.dated.get(&d).copied().or_else(|| self.make_dated(d))).collect();
        for x in was.iter().filter(|x| !now.contains(x)) {
            self.taking_of.remove(x, &s);
            if self.taking_of.of(x).is_empty() {
                self.drop_dated(*x);
            }
        }
        for x in &now {
            self.taking_of.insert(*x, s);
        }
        self.follow_doubt(s);
        if now != was {
            self.items[s].under = now;
        }
    }

    /// Successions `of` came or went: the answers to them.
    pub fn follow_answers(&mut self, of: impl Iterator<Item = SuccessionId>) {
        for c in of {
            let from = (c, Tid::from_bytes([0; 24]));
            let words: Vec<Slot> = self.against.range(from..).take_while(|x| x.0.0 == c).flat_map(|x| x.1.iter().copied()).collect();
            words.into_iter().for_each(|w| self.follow_dated(w, true));
        }
    }

    /// `d` as an item, ordered by the succession's ID as by a commit's, of `author` whose grant there is `e`.
    pub fn as_dated(&self, d: Dated, author: ActorId, e: E) -> Option<Item> {
        let ts = self.actors.succession(&d.by)?.ts;
        Some(Item { key: Key { ts, author, commit: d.by.into(), part: d.id().1 }, id: d.id(), author, on: d.on, by: e, well: true, auth: [Auth::yes(), Auth::yes()], dated: Some(d), ..Item::nil() })
    }

    fn make_dated(&mut self, d: Dated) -> Option<Slot> {
        let author = self.actors.succession(&d.by)?.actor;
        let e = self.intern((author, d.on));
        let it = self.as_dated(d, author, e)?;
        let (id, k) = (it.id, it.key);
        let s = self.slot(it);
        self.ids.insert(id, s);
        self.dated.insert(d, s);
        self.dated_by.insert(d.by, s);
        mark(&mut self.grants[e].resting, (k, s), true);
        self.due.could.insert((k, s));
        self.ask_for(d.by.into());
        Some(s)
    }

    fn drop_dated(&mut self, s: Slot) {
        self.set_could(s, false);
        let it = std::mem::replace(&mut self.items[s], Item::nil());
        let Some(d) = it.dated else { return };
        self.ids.remove(&it.id);
        self.dated.remove(&d);
        self.dated_by.remove(&d.by, &s);
        mark(&mut self.grants[it.by].resting, (it.key, s), false);
        self.due.could.remove(&(it.key, s));
        if self.dated_by.of(&d.by).is_empty() {
            self.ask_no_more(&d.by.into());
        }
        self.freed.push(s);
    }

    /// `it` in a slot of its own.
    fn slot(&mut self, it: Item) -> Slot {
        match self.free.pop_back() {
            Some(s) => {
                self.items[s] = it;
                s
            }
            None => {
                self.items.push(it);
                self.items.len() - 1
            }
        }
    }

    fn ask_for(&mut self, c: CommitId) {
        self.asking.insert(c);
        for s in self.named.of(&c).iter().copied().collect::<Vec<_>>() {
            self.speaks.insert(s, c);
        }
    }

    fn ask_no_more(&mut self, c: &CommitId) {
        self.asking.remove(c);
        for s in self.named.of(c).iter().copied().collect::<Vec<_>>() {
            self.speaks.remove(&s, c);
        }
    }

    /// The parts of commit `c`, or what succession `c` takes by its date.
    fn of_name(&self, c: &CommitId) -> impl Iterator<Item = Slot> + '_ {
        self.commits.get(c).into_iter().flat_map(|v| v.iter().copied()).chain(self.dated_by.of(&SuccessionId(c.0)).iter().copied().collect::<Vec<_>>())
    }

    fn auths(&self, c: &CommitId, author: &ActorId, signed: &[ActorKeyId]) -> [Auth; 2] {
        if self.forced.contains(c) {
            return [Auth::yes(), Auth::yes()];
        }
        [Role::Write, Role::Admin].map(|l| self.actors.auth(author, signed, l, Rivals::Own))
    }

    /// The acts reading what `e` gives from `k` on are judged again.
    fn move_resting(&mut self, e: E, k: Key) {
        let acts: Vec<Act> = self.reading_grant(e, k).collect();
        self.due.moved.extend(acts);
    }

    /// The acts reading what grant `e` gives after `k`: those resting on it, and those words resting on it speak for or answer.
    pub fn reading_grant(&self, e: E, k: Key) -> impl Iterator<Item = Act> + '_ {
        let ed = self.ed(e);
        let vouched = ed.resting.range((k, 0)..).filter(|x| self.it(x.1).idle()).flat_map(|x| self.spoken_for(x.1));
        ed.resting.range((k, 0)..).flat_map(|x| self.it(x.1).acts(x.1)).chain(vouched)
    }

    /// The commits whose words from part `w`, or from what rests on such words, are asked for as others fall.
    pub fn spoken(&self, w: Slot) -> BTreeSet<CommitId> {
        let (mut out, mut todo) = (BTreeSet::new(), vec![w]);
        while let Some(w) = todo.pop() {
            for c in self.speaks.of(&w) {
                if out.insert(*c) {
                    todo.extend(self.commits.get(c).into_iter().flat_map(|v| v.iter()).filter(|&&s| self.it(s).speaks()));
                }
            }
        }
        crate::count::walked(out.len() as u64);
        out
    }

    /// All commits that what part `w` says may count otherwise with: those `spoken`, and what words name of content.
    pub fn told_by(&self, w: Slot) -> BTreeSet<CommitId> {
        let mut out = self.spoken(w);
        let words = out.iter().filter_map(|c| self.commits.get(c)).flat_map(|v| v.iter().copied()).chain([w]);
        let named: Vec<CommitId> = words.filter(|&s| self.it(s).idle()).flat_map(|s| self.it(s).list.iter().flat_map(|l| l.commits().to_vec()).collect::<Vec<_>>()).collect();
        out.extend(named);
        out
    }

    /// What the words that `id`, a succession's taking, may take count otherwise with.
    pub fn words_under(&self, id: &WriteId) -> BTreeSet<CommitId> {
        let of = self.ids.get(id).into_iter().flat_map(|x| self.taking_of.of(x).iter().copied().collect::<Vec<_>>());
        of.filter(|&s| self.it(s).speaks()).flat_map(|s| self.told_by(s)).collect()
    }

    /// The acts among them, and the answers by such words.
    fn spoken_for(&self, w: Slot) -> impl Iterator<Item = Act> + '_ {
        let all = self.spoken(w);
        let words = all.iter().filter_map(|c| self.commits.get(c)).flat_map(|v| v.iter().copied()).chain([w]);
        let answers: Vec<Act> = words.flat_map(|w| self.answered_by(w).collect::<Vec<_>>()).collect();
        all.into_iter().flat_map(|c| self.of_name(&c).collect::<Vec<_>>()).flat_map(|s| self.it(s).acts(s)).chain(answers)
    }

    /// The answers that words `w` may uphold.
    fn answered_by(&self, w: Slot) -> impl Iterator<Item = Act> + '_ {
        let it = self.it(w);
        it.against.iter().flat_map(|a| a.iter()).filter_map(|c| self.dated.get(&Dated { by: SuccessionId(c.0), on: it.on, need: Need::Words })).filter(|&&s| self.it(s).could).map(|&s| taking(s))
    }

    pub fn grant(&self, actor: &ActorId, target: &Tid) -> Option<E> {
        self.grant_ids.get(&(*actor, *target)).copied()
    }
    pub fn ed(&self, e: E) -> &GrantInfo {
        &self.grants[e]
    }
    pub fn it(&self, s: Slot) -> &Item {
        &self.items[s]
    }
    pub fn part(&self, id: &WriteId) -> Option<(Slot, &Item)> {
        self.ids.get(id).map(|&s| (s, self.it(s)))
    }

    /// Whether part `s` is its author's by its keys, and as it came in time against all these leave to ask about, nobody speaking against
    /// those on its thing.
    fn had_in_time(&self, s: Slot) -> bool {
        struct InTime<'a>(&'a Parts, Tid);
        impl crate::auth::Says for InTime<'_> {
            fn word(&mut self, _: &SuccessionId) -> bool {
                false
            }
            fn takes(&mut self, _: &SuccessionId) -> bool {
                true
            }
            fn answered(&mut self, c: &SuccessionId) -> bool {
                !self.0.against.of(&(*c, self.1)).is_empty()
            }
        }
        let it = self.it(s);
        [Role::Write, Role::Admin].into_iter().all(|l| it.auth(l).holds(it.received, &mut InTime(self, it.on)))
    }

    /// Whether part `s` is among those whose author is in doubt.
    pub fn follow_doubt(&mut self, s: Slot) {
        let it = self.it(s);
        let on = it.could && it.dated.is_none() && !self.had_in_time(s);
        mark(&mut self.doubt, s, on);
    }

    /// The held commits of `actor` on `target` with a grant write or words.
    pub fn resting(&self, actor: &ActorId, target: &Tid) -> BTreeSet<CommitId> {
        self.grant(actor, target).into_iter().flat_map(|e| self.ed(e).resting.iter()).map(|x| self.it(x.1)).filter(|it| it.dated.is_none()).map(|it| it.id.0).collect()
    }

    /// A commit's grant writes and words as items.
    fn compile(&mut self, c: &Commit) -> Vec<Item> {
        let mut sets: BTreeSet<(ActorId, Tid)> = BTreeSet::new();
        let twice = c.parts.iter().any(|p| matches!(&p.kind, PartKind::Grant(w) if !sets.insert((w.actor, p.on))));
        let auth = self.auths(&c.id, &c.author, &c.signed);
        let signed: Arc<[ActorKeyId]> = c.signed.clone().into();
        let mut out = vec![];
        for (n, p) in (0u32..).zip(&c.parts) {
            let PartKind::Grant(w) = &p.kind else { continue };
            let (by, e) = (self.intern((c.author, p.on)), self.intern((w.actor, p.on)));
            out.push(Item {
                key: Key { ts: c.ts, author: c.author, commit: c.id, part: n },
                id: WriteId(c.id, n),
                author: c.author,
                signed: signed.clone(),
                received: c.received,
                on: p.on,
                e,
                value: w.value,
                list: w.list.clone(),
                against: None,
                by,
                // (nobody lowers what the public has by its own keys, which everybody holds: spec/permissions.md §1.1)
                well: !(twice || by == e && c.author.is_public()),
                leave: by == e,
                auth: auth.clone(),
                could: false,
                dated: None,
                under: vec![],
            });
        }
        if let Some(w) = &c.word {
            let by = self.intern((c.author, w.on));
            out.push(Item { key: Key { part: WORDS, ..Key::start(c.ts) }, id: WriteId(c.id, WORDS), author: c.author, signed, received: c.received, on: w.on, e: E::MAX, value: None, list: Some(w.names.clone()), against: Some(w.against.clone().into()), by, well: true, leave: false, auth, could: false, dated: None, under: vec![] });
        }
        out
    }

    /// Takes in commits not held.
    pub fn take(&mut self, commits: &[&Commit]) {
        for c in commits {
            let mut slots = vec![];
            if c.word.is_some() || c.parts.iter().any(|p| matches!(p.kind, PartKind::Grant(_) | PartKind::Delta(Delta { class: DeltaClass::Purge { .. }, .. }))) {
                self.ask_for(c.id);
            }
            for it in self.compile(c) {
                let s = match self.free.pop_back() {
                    Some(s) => s,
                    None => {
                        self.items.push(self.items.nil.clone());
                        self.items.len() - 1
                    }
                };
                self.index(&it, s, true);
                self.items[s] = it;
                self.move_spoken(s);
                self.doubt_again(s);
                self.follow_dated(s, true);
                slots.push(s);
            }
            self.commits.insert(c.id, Arc::new(slots));
        }
    }

    fn index(&mut self, it: &Item, s: Slot, on: bool) {
        let k = (it.key, s);
        if on {
            self.ids.insert(it.id, s);
            self.due.could.insert(k);
        } else {
            self.ids.remove(&it.id);
            self.due.could.remove(&k);
        }
        for a in it.signed.iter() {
            self.by_key.mark((it.author, *a), s, on);
        }
        mark(&mut self.grants[it.by].resting, k, on);
        if !it.idle() {
            mark(&mut self.grants[it.e].on, k, on);
        }
        for c in it.against.iter().flat_map(|a| a.iter()) {
            self.against.mark((SuccessionId(c.0), it.on), s, on);
        }
        for c in it.list.iter().flat_map(|l| l.commits()) {
            self.named.mark(*c, s, on);
            for r in it.against.iter().flat_map(|a| a.iter()) {
                self.vouched.mark((*r, *c), s, on);
            }
            if !on || self.asking.contains(c) {
                self.speaks.mark(s, *c, on);
            }
        }
    }

    /// Forgets held commits.
    pub fn forget(&mut self, commits: &[CommitId]) {
        for c in commits {
            for &s in self.commits.remove(c).iter().flat_map(|v| v.iter()) {
                self.set_could(s, false);
                self.move_spoken(s);
                self.follow_dated(s, false);
                let it = std::mem::replace(&mut self.items[s], Item::nil());
                self.index(&it, s, false);
                self.items[s] = it;
                self.doubt_again(s);
                self.items[s] = Item::nil();
                self.freed.push(s);
            }
            self.ask_no_more(c);
        }
    }

    /// The successions that words of `commits` speak against, and where.
    pub fn answers_of(&self, commits: &[CommitId]) -> BTreeSet<(SuccessionId, Tid)> {
        commits.iter().filter_map(|c| self.commits.get(c)).flat_map(|v| v.iter()).flat_map(|&s| self.answers(s)).collect()
    }
    /// Those of words `s`.
    pub fn answers(&self, s: Slot) -> impl Iterator<Item = (SuccessionId, Tid)> + '_ {
        let it = self.it(s);
        it.against.iter().flat_map(|a| a.iter()).map(|c| (SuccessionId(c.0), it.on))
    }

    /// Words `s` came or went: what came in time against those they speak against may be in doubt now, or no more.
    fn doubt_again(&mut self, s: Slot) {
        let it = self.it(s);
        let of: Vec<Slot> = it.against.iter().flat_map(|a| a.iter()).filter_map(|c| self.dated.get(&Dated { by: SuccessionId(c.0), on: it.on, need: Need::Words }).copied()).collect();
        for x in of {
            self.due.could.insert((self.it(x).key, x));
            for s in self.taking_of.of(&x).iter().copied().collect::<Vec<_>>() {
                self.follow_doubt(s);
            }
        }
    }

    /// Words `s` come, go or are read otherwise: the acts they speak for are judged again.
    fn move_spoken(&mut self, s: Slot) {
        if self.it(s).speaks() {
            let acts: Vec<Act> = self.spoken_for(s).collect();
            self.due.moved.extend(acts);
        }
    }

    /// The ways act `a` may stand (spec/validity.md §1.3), each resting on its author's grant, which a self-revoke lowers.
    pub fn grounds(&self, a: Act) -> impl Iterator<Item = Ground> + use<> {
        let it = self.it(slot(a));
        let one = |g| [Some(g), None];
        let all = match it.gives() {
            _ if let Some(d) = it.dated => one(Ground::of(d.need, Role::Admin)),
            _ if it.leave && a == giving(slot(a)) => one(Ground { dated: Need::Role(Role::Sync), ..Ground::of(Need::Role(Role::Admin), Role::Admin) }),
            _ if it.leave => one(Ground { dated: Need::Role(Role::Sync), ..Ground::of(Need::left(it.value.as_ref()), Role::Admin) }),
            Some(r) if a == giving(slot(a)) => Ground::giving(r),
            _ => one(Ground::of(Need::Role(Role::Admin), Role::Admin)),
        };
        all.into_iter().flatten()
    }

    /// The acts whose judging reads act `a`.
    pub fn readers(&self, a: Act) -> BTreeSet<Act> {
        let s = slot(a);
        let it = self.it(s);
        let mut out = BTreeSet::new();
        if a == taking(s) || it.leave {
            if it.dated.is_some() {
                for &x in self.taking_of.of(&s) {
                    out.extend(self.it(x).acts(x));
                    if self.it(x).speaks() {
                        out.extend(self.spoken_for(x));
                    }
                }
                return out;
            }
            if it.lowering() {
                // those it may strike, and those kept by a word it may strike
                for x in self.ed(it.e).resting.range(..(it.key.first(), 0)) {
                    out.extend(self.it(x.1).acts(x.1));
                    if self.it(x.1).speaks() {
                        out.extend(self.spoken_for(x.1));
                    }
                }
            }
        }
        out.extend(self.reading_grant(it.e, it.key.last()));
        out
    }
}

/// A table indexed by `u32`, reading its nil element past its end: no index panics. Persistent
/// (`imbl::Vector`, each row behind an `Arc`): a clone is a pointer copy, and a write copies one
/// path of the tree and the row written.
#[derive(Clone)]
pub(super) struct Tab<V: Clone> {
    rows: imbl::Vector<Arc<V>>,
    nil: V,
}

impl<V: Clone> Tab<V> {
    fn new(nil: V) -> Tab<V> {
        Tab { rows: imbl::Vector::new(), nil }
    }
    pub fn len(&self) -> u32 {
        self.rows.len() as u32
    }
    fn push(&mut self, x: V) {
        self.rows.push_back(Arc::new(x));
    }
}

impl<V: Clone> std::ops::Index<u32> for Tab<V> {
    type Output = V;
    fn index(&self, i: u32) -> &V {
        self.rows.get(i as usize).map_or(&self.nil, |x| &**x)
    }
}

impl<V: Clone> std::ops::IndexMut<u32> for Tab<V> {
    fn index_mut(&mut self, i: u32) -> &mut V {
        match self.rows.get_mut(i as usize) {
            Some(x) => Arc::make_mut(x),
            None => &mut self.nil,
        }
    }
}
