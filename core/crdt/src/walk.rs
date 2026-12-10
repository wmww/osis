//! The one walk over the writes a fragment holds (`walk`): each as its position (a `Place` path),
//! its kind and its stamp (spec/crdt.md §4.8 Which write), with the records holding them. What
//! a caller asks of a fragment's writes (winners, copies, the writes held, the writes a read
//! shows, value-carrying writes) is a `Sink` over it.

use crate::fragment::{Bag, Eid, Elem, Entry, Enum, Fragment, Map, Meta, Register, Set, Slots, Struct};
use crate::seq::{Seq, SeqContent, SeqElem};
use crate::stamp::{Dot, Source, SourceKind, Stamp};
use crate::winners::{Kind, Place};
use std::collections::BTreeMap;

/// A record the walk meets, before its writes and content.
#[derive(Clone, Copy)]
pub(crate) enum Rec<'a> {
    /// A set or bag element, and whether a value removal hides it (§5.5).
    Elem(&'a Dot, &'a Elem, bool),
    Entry(&'a Eid, &'a Entry),
    /// A sequence record (whole, a range record too, unless the sink expands them) and whether
    /// the sequence is text.
    Seq(&'a Dot, &'a SeqElem, bool),
}

impl Rec<'_> {
    /// Whether the record holds its creation, so its identity is a write of its creator
    /// (spec/history.md §1, live writes). A tombstone holds only the remover's reset; a record
    /// holding others' writes into it, or a sequence record whose creation a reset pruned, only
    /// those writes, each by its own stamp.
    fn created(self) -> bool {
        match self {
            // a set or bag element's creation is its value register; a value removal's record
            // is the removal's own
            Rec::Elem(_, x, _) => x.frag.is_some() || x.gone.is_some(),
            Rec::Entry(_, e) => e.created.is_some(),
            Rec::Seq(_, e, _) => e.created.is_some(),
        }
    }
}

/// What the walk does after a sink looked at a record.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    On,
    /// The record's own writes, but not its content.
    NoContent,
    Stop,
}

/// Where the walk puts what it finds.
pub(crate) trait Sink {
    /// The writes that win (§4.8) instead of every write held: of a sequence element's position
    /// writes only `cur`; a text flag write only where it wins; no text creation under a delete
    /// but an embedded char's (a copy of its register write, §7, which no delete beats); nothing
    /// inside a set element a value removal hides; a map dot's records as their join. Records
    /// are then not shown (`rec`, `left`).
    const WINNING: bool = false;
    /// Sequence range records one element at a time. Else whole: their writes are their first
    /// element's (the record, `rec`, says how many elements it stands for).
    const EXPAND: bool = false;
    /// Write `kind` stamped `s` at position `path`; `true` stops the walk. Every stamp as held:
    /// a sequence element's creation is stamped with its dot, `Derived` ones too.
    fn put(&mut self, path: &[Place], kind: Kind, s: &Stamp) -> bool;
    /// A record of the collection at `path`.
    fn rec(&mut self, _path: &[Place], _r: Rec<'_>) -> Next {
        Next::On
    }
    /// A slot of a `Slots` position or an enum payload at `path`; `read()`: the position reads
    /// it (the chosen slot, §7; the current case's payload, §5.4). `false` skips it.
    fn part(&mut self, _path: &[Place], _read: &dyn Fn() -> bool) -> bool {
        true
    }
    /// After a record's writes and content, unless the walk stopped.
    fn left(&mut self, _r: Rec<'_>) {}
}

/// Walks `f`'s writes depth first (a position's own writes, then each record: its own writes,
/// then its content at `Place::In`) until the sink stops it; `true` if it did.
pub(crate) fn walk<S: Sink>(f: &Fragment, out: &mut S) -> bool {
    Walk { path: Vec::new(), out }.frag(f)
}

struct Walk<'s, S> {
    path: Vec<Place>,
    out: &'s mut S,
}

impl<S: Sink> Walk<'_, S> {
    fn put(&mut self, kind: Kind, s: Option<&Stamp>) -> bool {
        s.is_some_and(|s| self.out.put(&self.path, kind, s))
    }

    fn under(&mut self, p: Place, f: impl FnOnce(&mut Self) -> bool) -> bool {
        self.path.push(p);
        let r = f(self);
        self.path.pop();
        r
    }

    fn rec(&mut self, r: Rec<'_>) -> Next {
        if S::WINNING { Next::On } else { self.out.rec(&self.path, r) }
    }

    fn left(&mut self, r: Rec<'_>) {
        if !S::WINNING {
            self.out.left(r);
        }
    }

    /// Whether to walk a slot or payload (`Sink::part`).
    fn part(&mut self, read: &dyn Fn() -> bool) -> bool {
        S::WINNING || self.out.part(&self.path, read)
    }

    fn meta(&mut self, m: &Meta) -> bool {
        self.put(Kind::Reset, m.reset.as_ref()) || self.put(Kind::W, m.w.as_ref())
    }

    fn reg(&mut self, r: &Register) -> bool {
        self.put(Kind::Reset, r.reset.as_ref()) || self.put(Kind::Value, r.write.as_ref().map(|w| &w.stamp))
    }

    /// A record's content.
    fn inside(&mut self, f: &Fragment) -> bool {
        self.under(Place::In, |w| w.frag(f))
    }

    fn frag(&mut self, f: &Fragment) -> bool {
        match f {
            Fragment::Register(r) => self.reg(r),
            Fragment::Slots(Slots { reg, slots }) => {
                let chosen = || f.chosen_slot();
                let reg_read = |r: &Register| matches!(chosen(), crate::state::SlotRef::Reg(x) if std::ptr::eq(x, r));
                let slot_read = |s: &Fragment| matches!(chosen(), crate::state::SlotRef::Frag(x) if std::ptr::eq(x, s));
                reg.as_ref().is_some_and(|r| self.part(&|| reg_read(r)) && self.reg(r)) || slots.values().any(|x| self.part(&|| slot_read(x)) && self.frag(x))
            }
            Fragment::Bag(Bag { meta: m, elems: es, .. }) | Fragment::Set(Set { meta: m, elems: es }) => self.meta(m) || self.elems(es),
            Fragment::Struct(Struct { meta: m, fields }) => self.meta(m) || fields.iter().any(|(k, x)| self.under(Place::Field(*k), |w| w.frag(x))),
            Fragment::Enum(Enum { meta: m, case, payloads }) => {
                let current = |k: u64| case.as_ref().is_some_and(|c| c.case == k);
                self.meta(m) || self.put(Kind::Case, case.as_ref().map(|c| &c.stamp)) || payloads.iter().any(|(k, x)| self.under(Place::Case(*k), |w| w.part(&|| current(*k)) && w.frag(x)))
            }
            Fragment::Map(m) => self.meta(&m.meta) || if S::WINNING { self.joined_entries(m) } else { self.entries(m) },
            Fragment::Seq(s) => self.meta(&s.meta) || self.seq(s),
        }
    }

    /// A set's or bag's elements; a value removal is a write of its own, beside its record's
    /// element (§5.5).
    fn elems(&mut self, es: &BTreeMap<Dot, Elem>) -> bool {
        let gone = crate::fragment::removed(es);
        for (d, e) in es {
            let hidden = crate::fragment::hidden(d, e, &gone);
            let next = self.rec(Rec::Elem(d, e, hidden));
            // an element a value removal hides does not win: it stays hidden (§5.5)
            let stop = next == Next::Stop
                || e.gone.as_ref().is_some_and(|g| self.under(Place::Gone(d.clone()), |w| w.put(Kind::Reset, Some(&g.stamp))))
                || self.under(Place::Elem(d.clone()), |w| {
                    w.put(Kind::Reset, e.reset.as_ref()) || (next == Next::On && !(S::WINNING && hidden) && e.frag.as_deref().is_some_and(|f| w.inside(f)))
                });
            if stop {
                return true;
            }
            self.left(Rec::Elem(d, e, hidden));
        }
        false
    }

    /// A map's records, each alone.
    fn entries(&mut self, m: &Map) -> bool {
        for (id, e) in &m.entries {
            let next = self.rec(Rec::Entry(id, e));
            let stop = next == Next::Stop
                || self.under(Place::Entry(id.dot.clone()), |w| {
                    w.put(Kind::Reset, e.reset.as_ref()) || w.put(Kind::Created, e.created.as_ref()) || (next == Next::On && e.frag.as_deref().is_some_and(|f| w.inside(f)))
                });
            if stop {
                return true;
            }
            self.left(Rec::Entry(id, e));
        }
        false
    }

    /// A map dot's records as one entry, their join (§5.6): the greatest reset and creation,
    /// and the join of their contents.
    fn joined_entries(&mut self, m: &Map) -> bool {
        let mut it = m.entries.iter().peekable();
        while let Some((id, first)) = it.next() {
            let mut recs = vec![first];
            while let Some((x, e)) = it.peek()
                && x.dot == id.dot
            {
                recs.push(e);
                it.next();
            }
            let stop = self.under(Place::Entry(id.dot.clone()), |w| {
                let max = |f: fn(&Entry) -> Option<&Stamp>| recs.iter().filter_map(|e| f(e)).max().cloned();
                if w.put(Kind::Reset, max(|e| e.reset.as_ref()).as_ref()) || w.put(Kind::Created, max(|e| e.created.as_ref()).as_ref()) {
                    return true;
                }
                let mut frags = recs.iter().filter_map(|e| e.frag.as_deref());
                let Some(x) = frags.next() else { return false };
                let mut j = std::borrow::Cow::Borrowed(x);
                frags.for_each(|z| _ = j.to_mut().join(z.clone()));
                w.inside(&j)
            });
            if stop {
                return true;
            }
        }
        false
    }

    fn seq(&mut self, s: &Seq) -> bool {
        for (d, e) in s.elems() {
            if S::EXPAND && e.span > 1 {
                for k in 0..e.span {
                    let (d, e) = crate::seq_span::piece(d, e, k, 1);
                    if self.item(s.text, &d, &e) {
                        return true;
                    }
                }
            } else if self.item(s.text, d, e) {
                return true;
            }
        }
        false
    }

    fn item(&mut self, text: bool, d: &Dot, e: &SeqElem) -> bool {
        let next = self.rec(Rec::Seq(d, e, text));
        let stop = next == Next::Stop
            || self.under(Place::Item(d.clone()), |w| {
                let created = e.created.as_ref().map(|c| &c.0).filter(|c| !S::WINNING || !(text && e.deletes()) || c.dot.src.is_derived());
                // the position write stamped with the element's dot is the creation's own (a dot
                // is one write, §2.1); of the others, only `cur` wins
                let pos = e.pos.iter().take(if S::WINNING { 1 } else { e.pos.len() }).filter(|p| p.0.dot != *d);
                // a text flag write below the creation is held, beaten (§5.7), as `prev` is
                let flag = e.deleted.as_ref().filter(|_| !S::WINNING || !text || e.win_flag().is_some()).map(|(f, del)| {
                    let kind = match (text, del) {
                        (false, _) => Kind::ElemReset,
                        (true, true) => Kind::Delete,
                        (true, false) => Kind::Undelete,
                    };
                    (kind, f)
                });
                w.put(Kind::Created, created)
                    || pos.clone().any(|p| w.put(Kind::Pos, Some(&p.0)))
                    || flag.is_some_and(|(k, f)| w.put(k, Some(f)))
                    || (next == Next::On && matches!(&e.content, SeqContent::Frag(x) if w.inside(x)))
            });
        if stop {
            return true;
        }
        self.left(Rec::Seq(d, e, text));
        false
    }
}

/// `Fragment::writes`: the writes held by origin dot, stamps with their `ts`, and each record
/// identity whose creation is held (`Rec::created`) with its creation's `ts` where the record
/// carries it.
struct Writes(Vec<(Dot, Option<osis_base::Ts>)>);

impl Sink for Writes {
    const EXPAND: bool = true;
    fn put(&mut self, _: &[Place], _: Kind, s: &Stamp) -> bool {
        self.0.push((s.dot.origin().clone(), Some(s.ts)));
        false
    }
    fn rec(&mut self, _: &[Place], r: Rec<'_>) -> Next {
        let ts = match r {
            _ if !r.created() => return Next::On,
            Rec::Elem(d, x, _) => match x.frag.as_deref() {
                // the value register is written only by the element's creation (spec/crdt.md §5.5)
                Some(Fragment::Register(r)) => r.write.as_ref().filter(|w| w.stamp.dot.src == d.src).map(|w| w.stamp.ts),
                _ => x.gone.as_ref().filter(|g| g.stamp.dot.src == d.src).map(|g| g.stamp.ts),
            },
            Rec::Entry(_, e) => e.created.as_ref().map(|c| c.ts),
            Rec::Seq(_, e, _) => e.created.as_ref().map(|(st, _)| st.ts),
        };
        let d = match r {
            Rec::Elem(d, ..) | Rec::Entry(Eid { dot: d, .. }, _) | Rec::Seq(d, ..) => d,
        };
        self.0.push((d.origin().clone(), ts));
        Next::On
    }
}

/// `Fragment::holds_owned_write` and `write_ranges`: the writes held (as `Writes`) as origin dot
/// ranges, against a predicate, stopping at the first hit; a range record's creations as one
/// range.
struct Any<'a>(&'a dyn Fn(&Source, u64, u64) -> bool);

impl Any<'_> {
    /// Origin dots of elements `d..d + n` (a `Derived` range has one origin).
    fn range(&self, d: &Dot, n: u64) -> bool {
        match d.src.kind() {
            SourceKind::Derived(o) => (self.0)(&o.src, o.ctr, o.ctr.saturating_add(1)),
            _ => (self.0)(&d.src, d.ctr, d.ctr.saturating_add(n)),
        }
    }
}

impl Sink for Any<'_> {
    fn put(&mut self, _: &[Place], _: Kind, s: &Stamp) -> bool {
        self.range(&s.dot, 1)
    }
    fn rec(&mut self, _: &[Place], r: Rec<'_>) -> Next {
        let hit = match r {
            _ if !r.created() => false,
            Rec::Elem(d, ..) | Rec::Entry(Eid { dot: d, .. }, _) => self.range(d, 1),
            Rec::Seq(d, e, _) => self.range(d, e.span),
        };
        if hit { Next::Stop } else { Next::On }
    }
}

/// `Fragment::holds_uncreated`.
struct Uncreated;

impl Sink for Uncreated {
    fn put(&mut self, _: &[Place], _: Kind, _: &Stamp) -> bool {
        false
    }
    fn rec(&mut self, _: &[Place], r: Rec<'_>) -> Next {
        if r.created() { Next::On } else { Next::Stop }
    }
}

/// `Fragment::shown_writes`: the value-carrying writes (§4.7) of what the read shows. Only the
/// chosen slot, the current case's payload and live records are walked; of a position, its
/// `W`, register value and case write; of a live set or bag element its creation; of a list
/// element its creation; of a text element the write its char is the value of (`char_by`).
/// Inside a live map record every write held counts (`keyed` deep): each carries the record's
/// key, which the read shows (§4.7, §5.6).
struct Shown<'a> {
    out: &'a mut std::collections::BTreeSet<Dot>,
    keyed: usize,
}

impl Sink for Shown<'_> {
    const EXPAND: bool = true;
    fn put(&mut self, _: &[Place], kind: Kind, s: &Stamp) -> bool {
        if self.keyed > 0 || matches!(kind, Kind::W | Kind::Value | Kind::Case) {
            self.out.insert(s.dot.origin().clone());
        }
        false
    }
    fn part(&mut self, _: &[Place], read: &dyn Fn() -> bool) -> bool {
        self.keyed > 0 || read()
    }
    fn rec(&mut self, _: &[Place], r: Rec<'_>) -> Next {
        let taken = match r {
            _ if self.keyed > 0 => {
                match r {
                    Rec::Entry(..) => self.keyed += 1,
                    Rec::Elem(d, ..) if r.created() => _ = self.out.insert(d.origin().clone()),
                    _ => {}
                }
                return Next::On;
            }
            Rec::Entry(id, e) => {
                let live = id.key.is_some() && e.created.is_some() && e.frag.as_deref().is_some_and(Fragment::present);
                if live {
                    self.keyed += 1;
                }
                // its creation is taken as a write inside it
                return if live { Next::On } else { Next::NoContent };
            }
            Rec::Elem(d, x, hidden) => (!hidden && x.frag.as_deref().is_some_and(Fragment::present)).then_some(d),
            Rec::Seq(d, el, true) => el.char_by().map(|(_, by)| by.map_or(d, |f| &f.dot)),
            Rec::Seq(d, el, false) => crate::seq::is_visible(el, false).then_some(d),
        };
        match taken {
            Some(d) => {
                self.out.insert(d.origin().clone());
                Next::On
            }
            None => Next::NoContent,
        }
    }
    fn left(&mut self, r: Rec<'_>) {
        // an entry not live left `keyed` at 0 and walked nothing inside
        if let Rec::Entry(..) = r
            && self.keyed > 0
        {
            self.keyed -= 1;
        }
    }
}

/// `Fragment::keyed_resets`.
struct KeyedResets;

impl Sink for KeyedResets {
    fn put(&mut self, _: &[Place], _: Kind, _: &Stamp) -> bool {
        false
    }
    fn rec(&mut self, _: &[Place], r: Rec<'_>) -> Next {
        match r {
            Rec::Entry(id, e) if id.key.is_some() && e.reset.is_some() => Next::Stop,
            _ => Next::On,
        }
    }
}

/// `Fragment::each_valued`: value-carrying writes (§4.7), and every write inside a keyed map
/// record (`keyed` deep), each of which carries its key.
struct Valued<'a> {
    f: &'a mut dyn FnMut(&Dot),
    keyed: usize,
}

impl Sink for Valued<'_> {
    fn put(&mut self, _: &[Place], kind: Kind, s: &Stamp) -> bool {
        if self.keyed > 0 || matches!(kind, Kind::W | Kind::Value | Kind::Case) {
            (self.f)(s.dot.origin());
        }
        false
    }
    fn rec(&mut self, _: &[Place], r: Rec<'_>) -> Next {
        match r {
            Rec::Entry(id, _) if id.key.is_some() => self.keyed += 1,
            Rec::Elem(d, ..) if self.keyed > 0 && r.created() => (self.f)(d.origin()),
            Rec::Seq(d, el, text) => {
                // an undelete's char is its flag write's own value
                if el.undel.is_some()
                    && let Some((st, _)) = &el.deleted
                {
                    (self.f)(st.dot.origin());
                }
                // a range record's creations (list) or chars (text), each its own
                let valued = !text && el.created.is_some() || matches!(el.content, SeqContent::Char(_));
                if valued || self.keyed > 0 && el.created.is_some() {
                    (0..el.span).for_each(|k| (self.f)(crate::seq_span::nth(d, k).origin()));
                }
            }
            _ => {}
        }
        Next::On
    }
    fn left(&mut self, r: Rec<'_>) {
        if let Rec::Entry(id, _) = r
            && id.key.is_some()
        {
            self.keyed -= 1;
        }
    }
}

/// `Fragment::copy_index`: the origin dots of the writes held (an embedded char's creation is
/// its register write's, §7).
pub(crate) struct Copies(pub(crate) std::collections::BTreeSet<Dot>);

impl Sink for Copies {
    const EXPAND: bool = true;
    fn put(&mut self, _: &[Place], _: Kind, s: &Stamp) -> bool {
        self.0.insert(s.dot.origin().clone());
        false
    }
}

/// `Fragment::holds_stamp`.
#[cfg(test)]
struct HoldsStamp<'a>(&'a Stamp);

#[cfg(test)]
impl Sink for HoldsStamp<'_> {
    const EXPAND: bool = true;
    fn put(&mut self, _: &[Place], _: Kind, s: &Stamp) -> bool {
        s == self.0
    }
}

/// `Fragment::holds_write`.
#[cfg(test)]
struct HoldsWrite<'a>(&'a Dot);

#[cfg(test)]
impl Sink for HoldsWrite<'_> {
    fn put(&mut self, _: &[Place], _: Kind, s: &Stamp) -> bool {
        s.dot.origin() == self.0
    }
    fn rec(&mut self, _: &[Place], r: Rec<'_>) -> Next {
        match r {
            Rec::Elem(d, x, _) if x.frag.is_some() && d.origin() == self.0 => Next::Stop,
            _ => Next::On,
        }
    }
}

impl Fragment {
    /// Whether some write held (as `writes` lists them) has its origin dot in a range
    /// `owned(src, lo, hi)` accepts (any counter in `lo..hi` owned); stops at the first, and
    /// never expands range records.
    pub fn holds_owned_write(&self, owned: &dyn Fn(&Source, u64, u64) -> bool) -> bool {
        walk(self, &mut Any(owned))
    }

    /// Calls `f` with the origin dot of every write held (as `writes` lists them), as counters
    /// `lo..hi` of a source: a range record's creations come as one range, never expanded.
    pub fn write_ranges(&self, f: &mut dyn FnMut(&Source, u64, u64)) {
        let f = std::cell::RefCell::new(f);
        let each = |s: &Source, lo: u64, hi: u64| {
            (f.borrow_mut())(s, lo, hi);
            false
        };
        walk(self, &mut Any(&each));
    }

    /// The writes the fragment holds (spec/history.md §1, live writes), by origin dot: every
    /// stamp with its `ts`, and each element or entry identity whose creation the record holds,
    /// with the creation's `ts` where the record carries it (a map entry's creation, a set or
    /// bag element's value register, a sequence element's creation stamp). A tombstone, a
    /// record holding only others' writes into it, and a sequence record whose creation a
    /// reset pruned add only those writes: their identity is no write held of its creator
    /// (spec/crdt.md §2.3 Attribution).
    pub fn writes(&self) -> Vec<(Dot, Option<osis_base::Ts>)> {
        let mut w = Writes(Vec::new());
        walk(self, &mut w);
        w.0
    }

    /// Whether some element or entry record here does not hold its creation (`writes`): a
    /// tombstone, or writes into a record this fragment did not create.
    pub fn holds_uncreated(&self) -> bool {
        walk(self, &mut Uncreated)
    }

    /// Whether a keyed map entry record carries a reset: a removal or tombstone naming its key,
    /// allowed only in role-class aspects (spec/crdt.md §5.6).
    pub fn keyed_resets(&self) -> bool {
        walk(self, &mut KeyedResets)
    }

    /// Adds to `out` the origin dot of every write whose content the read of this fragment
    /// shows (`Shown`): what an undo writing back that read copies (spec/history.md §14 Undo
    /// expiry).
    pub fn shown_writes(&self, out: &mut std::collections::BTreeSet<Dot>) {
        walk(self, &mut Shown { out, keyed: 0 });
    }

    /// Calls `f` with the origin dot of every value-carrying write held here with its value
    /// (§4.7), and every write of a keyed map record (each carries the record's key). A dot may
    /// come more than once; once `remove_gone` took a dot's writes, a fragment names it no more.
    pub fn each_valued(&self, f: &mut dyn FnMut(&Dot)) {
        walk(self, &mut Valued { f, keyed: 0 });
    }

    /// Whether the fragment holds a write stamped exactly `s`: a register, case, reset or `W`
    /// write, a map entry's creation, a sequence element's creation (in a range record too),
    /// position or flag write. A record keyed by `s`'s dot whose creation is gone (a removed
    /// entry kept for its reset) does not count, nor another write sharing the dot.
    #[cfg(test)]
    pub fn holds_stamp(&self, s: &Stamp) -> bool {
        walk(self, &mut HoldsStamp(s))
    }

    /// Whether a write of the delta carrying dot `d` is here: a write stamped with its dot or a
    /// record's creation; a tombstone keyed by `d` (the remover's) is not.
    #[cfg(test)]
    pub fn holds_write(&self, d: &Dot) -> bool {
        walk(self, &mut HoldsWrite(d))
    }
}
