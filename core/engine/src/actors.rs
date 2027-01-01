//! The actors known here (spec/actors.md §1, §2): their records, their successions, and what each current one tells. They
//! prove themselves, so no commit brings them: `learn` is the one door. A succession, or what one tells, that cannot be judged yet is
//! as never received (`lacks`): sync asks for it again once what it is judged by came.
//!
//! Invariant: what is held of an actor is a function of what was shown of it, and of when each succession came, never of who
//! showed it: a succession is held once its signatures are its actor's by keys held here, whatever becomes of it (osis-perm).
//!
//! Held while a thing here names the actor (`State::syncs_keys`), and what a succession tells while an end has a
//! key it gave (spec/actors.md §7 Told): `settle` lets go of the rest.

use crate::engine::facts::{Fact, KeyOf, ValOf};
use crate::engine::maps::{JMap, JSetMap};
use crate::engine::rec::Rec;
use crate::engine::{Core, State, Tx, records};
use crate::error::{Error, Result};
use osis_base::memo::Verdicts;
use crate::apply::Lack;
use osis_base::{ActorId, ActingKey, ActingKeyId, ActorRecord, BlobId, SuccessionId, Value};
use osis_commit::{Record, RecordId, SignedSuccession};
use osis_perm::InnerAuthor;
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The records held.
pub struct Records(());

impl Fact for Records {
    const PREFIX: &'static [u8] = b"ar/";
    type Map = JMap<ActorId, ActorRecord>;
    type By = ();
}

impl Rec for ActorRecord {
    fn to(&self) -> Value {
        self.to_value()
    }
    fn from(v: &Value) -> Option<ActorRecord> {
        ActorRecord::from_value(v)
    }
}

/// A held succession.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub signed: Arc<SignedSuccession>,
    /// The wall ms it came at.
    pub received: u64,
    /// Who made it, once this node opened what it tells (spec/actors.md §6): kept when that goes.
    pub inner_author: Option<InnerAuthor>,
}

impl Held {
    /// The level it takes to make it: write for a write succession.
    pub(crate) fn level(&self) -> osis_base::Role {
        if matches!(self.signed.body.gives, osis_base::Gives::Write { .. }) { osis_base::Role::Write } else { osis_base::Role::Admin }
    }
}

impl Rec for Held {
    fn to(&self) -> Value {
        Value::List(vec![Value::Bytes(Record::Succession(self.signed.clone()).encode()), self.received.to(), self.inner_author.to()])
    }
    fn from(v: &Value) -> Option<Held> {
        let Value::List(x) = v else { return None };
        let [Value::Bytes(b), received, inner_author] = x.as_slice() else { return None };
        let Ok(Record::Succession(signed)) = Record::decode(b) else { return None };
        Some(Held { signed, received: Rec::from(received)?, inner_author: Rec::from(inner_author)? })
    }
}

/// The successions held, and by actor: all of them, and those that give each key.
pub struct Successions(());

impl Fact for Successions {
    const PREFIX: &'static [u8] = b"as/";
    type Map = JMap<SuccessionId, Held>;
    type By = JSetMap<(ActorId, Option<ActingKeyId>), SuccessionId>;
    fn by(id: &KeyOf<Self>, s: &ValOf<Self>) -> Vec<((ActorId, Option<ActingKeyId>), SuccessionId)> {
        let f = s.signed.actor();
        s.signed.body.gives.keys().into_iter().map(|k| Some(k.id())).chain([None]).map(|k| ((f, k), *id)).collect()
    }
}

/// The successions of which what they tell is held, the bytes in the store alone (`records::TOLD`): each with the open record blob the
/// engine makes again from them, whose bytes nobody keeps beside, and its length.
pub struct Tolds(());

impl Fact for Tolds {
    const PREFIX: &'static [u8] = b"at/";
    type Map = JMap<SuccessionId, Option<(BlobId, u64)>>;
    type By = ();
}

fn told_row(s: &SuccessionId) -> Vec<u8> {
    [records::TOLD, &s.0].concat()
}

/// A side of a fork of an actor's keys (`State::key_sides`), by when it came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeySide {
    /// The wall ms it came at, and the succession that began it; 0 and the actor's first set for the one the first to come went on.
    pub received: u64,
    pub by: SuccessionId,
}

impl State {
    /// The side of each key of `f` that is on one (spec/sync-store.md §5 Sides). A set is on none where every current set came of
    /// it. Else its side is that of a set it replaced where it was the first here to replace that one so, and else its own.
    ///
    /// Invariant: whoever holds keys of one side alone makes sides that come after all there are, and takes no set off its side: not
    /// by ending its line, nor by naming what it holds.
    pub(crate) fn key_sides(&self, f: &ActorId) -> BTreeMap<ActingKeyId, KeySide> {
        let actors = self.perm().keys(f).actors();
        let first = SuccessionId::first(f);
        // each set after those it names
        let sets = actors.stands(f);
        let came = |s: &SuccessionId| self.ix.successions.get(s).map_or(0, |h| h.received);
        let names = |s: &SuccessionId| self.ix.successions.get(s).map_or(&[][..], |h| &h.signed.body.names);
        let writes: BTreeSet<SuccessionId> = sets.iter().filter(|x| actors.is_write(&x.0)).map(|x| x.0).collect();
        // the admin set each is of, and the write sets of each
        let (mut admin_set, mut write_sets) = (BTreeMap::new(), BTreeMap::<SuccessionId, Vec<SuccessionId>>::new());
        for (s, ..) in &sets {
            let of = actors.admin_set(f, s).unwrap_or(*s);
            admin_set.insert(*s, of);
            write_sets.entry(of).or_default().push(*s);
        }
        // the sets each replaces
        let replaces = |s: &SuccessionId| -> BTreeSet<SuccessionId> { names(s).iter().filter_map(|n| if writes.contains(s) { Some(*n) } else { admin_set.get(n).copied() }).collect() };
        let mut heirs = BTreeMap::<(SuccessionId, bool), KeySide>::new();
        for (s, ..) in &sets {
            for of in replaces(s) {
                let me = KeySide { received: came(s), by: *s };
                heirs.entry((of, writes.contains(s))).and_modify(|x| *x = me.min(*x)).or_insert(me);
            }
        }
        let mut sides: BTreeMap<SuccessionId, KeySide> = [(first, KeySide { received: 0, by: first })].into();
        for (s, ..) in sets.iter().filter(|x| x.0 != first) {
            let of = replaces(s).into_iter().filter(|of| heirs.get(&(*of, writes.contains(s))).is_some_and(|x| x.by == *s));
            let side = of.filter_map(|of| sides.get(&of).copied()).min().unwrap_or(KeySide { received: came(s), by: *s });
            sides.insert(*s, side);
        }
        // what was handed over to each
        let mut handed = BTreeMap::<SuccessionId, Vec<SuccessionId>>::new();
        for (s, h) in self.successions(f).filter(|x| actors.counts(&x.0)) {
            if let osis_base::Gives::To(to) = &h.signed.body.gives {
                handed.entry(*to).or_default().extend(names(&s).iter().filter_map(|n| admin_set.get(n)).flat_map(|w| write_sets.get(w).into_iter().flatten()));
            }
        }
        // what every end came of, or was handed
        let mut all: Option<BTreeSet<SuccessionId>> = None;
        for (end, _) in actors.ends(f, true) {
            let (mut past, mut todo) = (BTreeSet::new(), vec![end]);
            while let Some(s) = todo.pop() {
                if past.insert(s) {
                    todo.extend(handed.get(&s).into_iter().flatten());
                    todo.extend(replaces(&s).into_iter().flat_map(|of| if writes.contains(&s) { vec![of] } else { write_sets.get(&of).cloned().unwrap_or_default() }));
                }
            }
            all = Some(all.map_or(past.clone(), |a| &a & &past));
        }
        let shared = all.unwrap_or_else(|| sides.keys().copied().collect());
        let mut out = BTreeMap::<ActingKeyId, Option<KeySide>>::new();
        for (s, k, _) in &sets {
            let side = sides.get(s).copied().filter(|_| !shared.contains(s));
            for k in k.admin.into_iter().chain([k.write]) {
                // (one of several sets is on the best of their sides)
                out.entry(k).and_modify(|x| *x = side.min(*x)).or_insert(side);
            }
        }
        out.into_iter().filter_map(|(k, s)| Some((k, s?))).collect()
    }

    /// The record of `f`: the public's by itself, held by no row and in no unit.
    pub fn actor(&self, f: &ActorId) -> Option<&ActorRecord> {
        self.ix.actors.get(f).or_else(|| f.is_public().then(osis_crypto::public_record))
    }

    /// The held successions of `f`, whatever comes of them.
    pub(crate) fn successions(&self, f: &ActorId) -> impl Iterator<Item = (SuccessionId, &Held)> {
        self.ix.successions.by().get(&(*f, None)).into_iter().flatten().filter_map(|s| Some((*s, self.ix.successions.get(s)?)))
    }

    /// The public halves of the keys `f` was ever given: by its record and each held succession.
    pub(crate) fn keys_of(&self, f: &ActorId) -> std::collections::BTreeMap<ActingKeyId, ActingKey> {
        let first = self.actor(f).into_iter().flat_map(|r| r.keys.keys().map(|x| x.1));
        first.chain(self.successions(f).flat_map(|s| s.1.signed.body.gives.keys())).map(|k| (k.id(), k.clone())).collect()
    }

    /// The one of them with this ID.
    pub(crate) fn key_of(&self, f: &ActorId, key: &ActingKeyId) -> Option<&ActingKey> {
        let first = self.actor(f).and_then(|r| r.keys.keys().map(|x| x.1).find(|k| k.id() == *key));
        first.or_else(|| {
            let by = self.ix.successions.by().get(&(*f, Some(*key)))?.iter().next()?;
            self.ix.successions.get(by)?.signed.body.gives.keys().into_iter().find(|k| k.id() == *key)
        })
    }

    /// Succession `id` as perm takes it.
    pub(crate) fn succession(&self, id: &SuccessionId) -> Option<osis_perm::Succession> {
        let h = self.ix.successions.get(id)?;
        let b = &h.signed.body;
        Some(osis_perm::Succession { id: *id, actor: b.by.actor, ts: b.ts, received: h.received, signed: b.by.keys().to_vec(), gives: (&b.gives).into(), names: b.names.clone(), puts_out: b.puts_out.clone(), inner_author: h.inner_author.clone() })
    }

    /// Whether an end of its actor's keys has a key that `s` gave anew (spec/actors.md §7 Told).
    /// Invariant: a write key given again does not count, or what every read key was told with would be held for as long as that stands.
    fn is_in_use(&self, s: &SuccessionId) -> bool {
        let Some(h) = self.ix.successions.get(s) else { return false };
        let f = h.signed.actor();
        let gave: BTreeSet<ActingKeyId> = h.signed.body.gives.keys().into_iter().map(ActingKey::id).filter(|k| !h.signed.body.by.keys().contains(k)).collect();
        self.perm().keys(&f).actors().ends(&f, true).iter().any(|(_, k)| k.admin.iter().chain([&k.write, &k.read]).any(|k| gave.contains(k)))
    }

    /// Whether a record is held.
    pub(crate) fn has_record(&self, r: &RecordId) -> bool {
        match r {
            RecordId::Thing(t) => self.created(t).is_some(),
            RecordId::Actor(f) => self.actor(f).is_some(),
            RecordId::Succession(s) => self.ix.successions.contains_key(s),
            RecordId::Told(s) => self.ix.tolds.contains_key(s),
        }
    }

    /// Whether what `r` is judged by is held, and it is held for something once it is learned.
    pub(crate) fn judges(&self, r: &Record) -> bool {
        match r {
            Record::Thing(_) | Record::Actor(_) => true,
            Record::Succession(s) => {
                let f = s.actor();
                self.actor(&f).is_some() && names(s).all(|n| *n == SuccessionId::first(&f) || self.ix.successions.contains_key(n)) && !crate::apply::drifts(self, s.body.ts)
            }
            Record::Told(s, _) => self.is_in_use(s),
        }
    }

    /// What a succession, or what one tells, waits for (`judges`), of which it is as never received until it comes; none: nothing, or
    /// it is another record.
    ///
    /// Invariant: whoever may show a record that nothing here can judge has no node keep it.
    pub(crate) fn lacks(&self, r: &Record) -> Option<Lack> {
        match r {
            Record::Succession(s) => {
                let f = s.actor();
                let unheld = names(s).find(|n| **n != SuccessionId::first(&f) && !self.ix.successions.contains_key(n));
                match unheld {
                    _ if self.actor(&f).is_none() => Some(Lack::Key(f)),
                    Some(n) => Some(Lack::Set(*n)),
                    None => crate::apply::drifts(self, s.body.ts).then_some(Lack::Key(f)),
                }
            }
            Record::Told(s, _) => (!self.ix.successions.contains_key(s)).then_some(Lack::Set(*s)),
            Record::Thing(_) | Record::Actor(_) => None,
        }
    }

    /// The records of `f`'s key unit (spec/sync-judgement.md §2 Key units).
    pub fn key_unit(&self, f: &ActorId) -> Vec<RecordId> {
        let of = self.successions(f).flat_map(|(s, _)| [RecordId::Succession(s)].into_iter().chain(self.ix.tolds.contains_key(&s).then_some(RecordId::Told(s))));
        self.ix.actors.get(f).map(|_| RecordId::Actor(*f)).into_iter().chain(of).collect()
    }
}

/// The rows are read: perm is to take them up, and the public, whom no row holds.
pub(crate) fn loaded(core: &mut Core) {
    let ix = &mut core.st.ix;
    ix.actors.keys().copied().chain([ActorId::PUBLIC]).for_each(|f| ix.held.touch_actor(f));
    ix.successions.keys().copied().for_each(|s| ix.held.touch_succession(s));
    ix.successions.iter().for_each(|(_, h)| core.latest.note(h.signed.actor(), h.signed.body.ts));
}

/// The sets `s` says something of: those it names, and the one it hands over to.
fn names(s: &SignedSuccession) -> impl Iterator<Item = &SuccessionId> {
    let to = if let osis_base::Gives::To(t) = &s.body.gives { Some(t) } else { None };
    s.body.names.iter().chain(to)
}

/// Holds `r`, where it can be judged (`State::judges`). Whether it was new. An error: it is false.
pub(crate) fn learn(tx: &mut Tx<'_>, r: Record) -> Result<bool> {
    let id = r.id();
    if tx.core.st.has_record(&id) || !tx.core.st.judges(&r) {
        return Ok(false);
    }
    let f = match r {
        Record::Thing(r) => return crate::apply::atomic::learn_record(tx, r),
        Record::Actor(r) => {
            let f = r.id();
            tx.core.ix.actors.put(Records(()), f, r);
            f
        }
        Record::Succession(s) => {
            check(&tx.core.st, &s)?;
            let (s_id, f, received) = (s.id(), s.actor(), tx.core.st.time.now());
            tx.core.latest.note(f, s.body.ts);
            tx.core.ix.successions.put(Successions(()), s_id, Held { signed: s, received, inner_author: None });
            tx.core.ix.held.touch_succession(s_id);
            f
        }
        Record::Told(s, sealed) => {
            let Some(h) = tx.core.ix.successions.get(&s).cloned() else { return Ok(false) };
            if !h.signed.tells(&sealed) {
                return Err(Error::BadInput("told other than the succession says"));
            }
            tx.txn.put_local(&told_row(&s), &sealed, Shred::No)?;
            tx.core.ix.tolds.put(Tolds(()), s, None);
            h.signed.actor()
        }
    };
    tx.core.st.loose.learned(&id);
    tx.core.touch();
    tx.core.ix.held.touch_actor(f);
    tx.core.update_perm();
    tx.core.st.claimed_by(&f).collect::<Vec<_>>().into_iter().for_each(|a| tx.core.duties.open(a));
    Ok(true)
}

/// Whether `s` is its actor's (spec/actors.md §2), each it names held.
///
/// Invariant: none is ever held of a freestanding actor, so whoever reads an actor's keys need not ask. Else whoever holds a link's text
/// would take out all who joined by it. An actor's ID fixes its kind, so every node says the same.
fn check(st: &State, s: &SignedSuccession) -> Result<()> {
    let f = s.actor();
    if st.actor(&f).is_none_or(|r| r.of().is_none()) {
        return Err(Error::BadInput("a succession of a freestanding actor"));
    }
    if names(s).filter_map(|n| st.ix.successions.get(n)).any(|h| h.signed.actor() != f) {
        return Err(Error::BadInput("a succession that names another actor's"));
    }
    let keys: Option<Vec<ActingKey>> = s.body.by.keys().iter().map(|k| st.key_of(&f, k).cloned()).collect();
    Ok(s.verify(&keys.ok_or(Error::BadInput("a succession by no key of its actor"))?)?)
}

/// The open record blob made again of what held succession `s` tells (`Tolds`).
pub(crate) fn set_told_blob(tx: &mut Tx<'_>, s: &SuccessionId, b: Option<(BlobId, u64)>) {
    tx.core.ix.tolds.put(Tolds(()), *s, b);
}

/// What held succession `s` tells, sealed.
pub(crate) fn told(tx: &mut Tx<'_>, s: &SuccessionId) -> Result<Option<Arc<[u8]>>> {
    if !tx.core.ix.tolds.contains_key(s) {
        return Ok(None);
    }
    Ok(tx.txn.get_local(&told_row(s))?.map(Into::into))
}

/// Held record `r`, whole.
pub(crate) fn record(tx: &mut Tx<'_>, r: &RecordId) -> Result<Option<Record>> {
    Ok(match r {
        RecordId::Thing(t) => tx.core.created(t).cloned().map(Record::Thing),
        RecordId::Actor(f) => tx.core.actor(f).cloned().map(Record::Actor),
        RecordId::Succession(s) => tx.core.ix.successions.get(s).map(|h| Record::Succession(h.signed.clone())),
        RecordId::Told(s) => told(tx, s)?.map(|b| Record::Told(*s, b)),
    })
}

/// Notes the inner author of held succession `s`.
pub(crate) fn set_inner_author(tx: &mut Tx<'_>, s: &SuccessionId, by: InnerAuthor) {
    if let Some(h) = tx.core.ix.successions.get(s).cloned() {
        tx.core.ix.successions.put(Successions(()), *s, Held { inner_author: Some(by), ..h });
        tx.core.ix.held.touch_succession(*s);
        tx.core.update_perm();
    }
}

/// Per actor held: whether nothing here names it, and the successions whose `told` is held for nothing.
pub(crate) type Table = Verdicts<ActorId, (bool, BTreeSet<SuccessionId>)>;

pub(crate) fn table(st: &State) -> Table {
    Verdicts::new("actors: held", 6, st.ix.actors.feed(), st.ix.actors.removals()).with(st.ix.actors.keys().copied())
}

/// Lets go of what nothing here holds an actor for, once no pass is in flight: one may bring what names it. A thing that left
/// names it while its grants are held: they are judged by its keys, this node's own by a link among them.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let judge = |tx: &mut Tx<'_>, f: &ActorId| {
        let st = &tx.core.st;
        let spent = st.successions(f).map(|s| s.0).filter(|s| st.ix.tolds.contains_key(s) && !st.is_in_use(s)).collect();
        (!st.syncs_keys(f) && st.ix.held.named_on(*f).next().is_none() && st.flights.none(), spent)
    };
    let due = crate::engine::tables::judged(tx, |c| &mut c.tables.actors, |tx, f| tx.core.actor(f).is_some(), judge, |_, _, v| !v.0 && v.1.is_empty());
    for (f, (gone, spent)) in due {
        let all: Vec<SuccessionId> = tx.core.successions(&f).map(|s| s.0).collect();
        for s in all.into_iter().filter(|s| gone || spent.contains(s)) {
            if let Some(made) = tx.core.ix.tolds.take(Tolds(()), &s) {
                if let Some((b, len)) = made {
                    tx.blobs.unmade(&b, None, len, false);
                }
                tx.txn.remove_local(&told_row(&s), Shred::No)?;
            }
            if gone {
                tx.core.ix.successions.take(Successions(()), &s);
                tx.core.ix.held.touch_succession(s);
                crate::keys::seeds::forget_succession(&mut tx.core.ix, &s);
            }
        }
        if gone {
            crate::keys::seeds::drop_seeds(tx, &f);
            tx.core.ix.actors.take(Records(()), &f);
            tx.core.latest.forget(&f);
            tx.core.ix.held.touch_actor(f);
            tx.core.update_perm();
        }
        tx.core.touch();
    }
    Ok(())
}
