//! Opens' rows in a peer's record (spec/sync-opens.md §5). A record is in memory while a connection holds it
//! or it shares something; its changes are written at the end of the node's step (`Opens::flush`), before the
//! step's sends go.

use super::{Member, RecPos, Record, Sides};
use crate::store::rows::tag::{ASKED, MEMBER, OPEN, OPENS, OWING, RECORD_AT, SHOWN};
use crate::types::{RecordId, SourceClass, Unit, UnitName};
use osis_base::{ActorId, Role, Tid};
use osis_engine::sync::{By, Roles};
use osis_proto::RecordAt;
use osis_store::{Error, R, Transaction, W};
use std::collections::BTreeSet;
use std::sync::Arc;

/// What changed of a record since it was last written.
#[derive(Clone, Debug, Default)]
pub(super) struct Dirty {
    pub core: bool,
    /// Taken by a connection: the most recently used.
    pub used: bool,
    pub pos: bool,
    pub members: BTreeSet<Unit>,
    pub owing: BTreeSet<UnitName>,
    pub open: BTreeSet<UnitName>,
    pub shown: BTreeSet<Tid>,
    pub asks: BTreeSet<UnitName>,
}

type Res<T> = std::result::Result<T, Error>;

fn corrupt() -> Error {
    Error::Corrupt("opens record row")
}

const ROLES: [Role; 4] = [Role::Sync, Role::Read, Role::Write, Role::Admin];
const CLASSES: [SourceClass; 4] = [SourceClass::Reader, SourceClass::Store, SourceClass::Wanted, SourceClass::Open];

fn byte_of<T: PartialEq>(all: &[T], x: &T) -> u8 {
    all.iter().position(|y| y == x).unwrap_or_default() as u8
}

fn of_byte<T: Copy>(all: &[T], b: u8) -> Res<T> {
    all.get(usize::from(b)).copied().ok_or_else(corrupt)
}

/// Whom it is of, met there or not, and, where the two found what they share, the position told and the sides then.
fn encode_core(r: &Record) -> Vec<u8> {
    let mut w = W::new();
    let Some((own, peer, name)) = &r.of else { return Vec::new() };
    w.raw(own.as_bytes()).raw(peer.as_bytes()).raw(name).u8(u8::from(r.met));
    let Some((at, sides)) = &r.told else { return w.take() };
    w.u64(*at);
    for (peer, side) in [(0, &sides.own), (2, &sides.peer)] {
        for (a, role) in side {
            w.u8(peer | u8::from(matches!(a, By::May(_)))).raw(a.actor().as_bytes()).u8(byte_of(&ROLES, role));
        }
    }
    w.take()
}

fn decode_core(v: &[u8], r: &mut Record) -> Res<()> {
    let mut d = R::new(v);
    r.of = Some((ActorId::from_bytes(d.array()?), ActorId::from_bytes(d.array()?), d.array()?));
    r.met = d.u8()? != 0;
    if d.is_empty() {
        return Ok(());
    }
    let at = d.u64()?;
    let (mut own, mut peer) = (Roles::new(), Roles::new());
    while !d.is_empty() {
        let (kind, a) = (d.u8()?, ActorId::from_bytes(d.array()?));
        let a = if kind & 1 == 0 { By::Now(a) } else { By::May(a) };
        let side = match kind >> 1 {
            0 => &mut own,
            1 => &mut peer,
            _ => return Err(corrupt()),
        };
        side.insert(a, of_byte(&ROLES, d.u8()?)?);
    }
    r.told = Some((at, Arc::new(Sides { own, peer })));
    Ok(())
}

/// A flag byte (1 own, 2 the peer's), own, the peer's, then the incarnations kept.
fn encode_pos(p: &RecPos) -> Vec<u8> {
    let mut w = W::new();
    w.u8(u8::from(p.own.is_some()) | u8::from(p.peer.is_some()) << 1);
    for at in p.own.iter().chain(&p.peer).chain(&p.ends) {
        w.raw(&at.inc).u64(at.count);
    }
    w.take()
}

fn decode_pos(v: &[u8]) -> Res<RecPos> {
    let mut r = R::new(v);
    let at = |r: &mut R<'_>| -> Res<RecordAt> { Ok(RecordAt { inc: r.array()?, count: r.u64()? }) };
    let flags = r.u8()?;
    let own = if flags & 1 != 0 { Some(at(&mut r)?) } else { None };
    let peer = if flags & 2 != 0 { Some(at(&mut r)?) } else { None };
    let mut ends = Vec::new();
    while !r.is_empty() {
        ends.push(at(&mut r)?);
    }
    Ok(RecPos { own, ends, peer })
}

/// Record `id`'s position as its rows hold it.
pub(super) fn pos(t: &mut Transaction<'_>, id: &RecordId) -> Res<RecPos> {
    t.record_get_wide_row(id, RECORD_AT, b"")?.map_or(Ok(RecPos::default()), |v| decode_pos(&v))
}

fn name_of(k: &[u8]) -> Res<UnitName> {
    Ok(UnitName(k.try_into().map_err(|_| corrupt())?))
}

/// Record `id` as its rows hold it: none once it is gone. O(what it shares).
pub(super) fn load(t: &mut Transaction<'_>, id: &RecordId) -> Res<Option<Record>> {
    let Some(rec) = t.record(id)? else { return Ok(None) };
    let mut r = Record { r: rec.r, ..Record::default() };
    decode_core(&t.record_get_wide_row(id, OPENS, b"")?.ok_or_else(corrupt)?, &mut r)?;
    r.pos = pos(t, id)?;
    for (s, _, v) in t.record_tag_rows(id, MEMBER)? {
        let [class, own, given] = v.as_slice() else { return Err(corrupt()) };
        r.members.insert(s, Member { class: of_byte(&CLASSES, *class)?, own: of_byte(&CLASSES, *own)?, counts: true, given: *given != 0 });
    }
    for (k, _) in t.record_wide_rows(id, OWING)? {
        r.owing.insert(name_of(&k)?);
    }
    for (k, _) in t.record_wide_rows(id, OPEN)? {
        r.open.insert(name_of(&k)?);
    }
    for (k, _) in t.record_wide_rows(id, ASKED)? {
        r.asks.insert(name_of(&k)?);
    }
    for (s, _, v) in t.record_tag_rows(id, SHOWN)? {
        r.shown.insert(s.tid().ok_or_else(corrupt)?, v.as_slice().try_into().map_err(|_| corrupt())?);
    }
    Ok(Some(r))
}

/// Writes what changed of record `id` (held as `r`).
pub(super) fn write(t: &mut Transaction<'_>, id: &RecordId, r: &Record, d: Dirty) -> Res<()> {
    if d.used {
        t.record_used(id)?;
    }
    if d.core {
        t.record_put_wide_row(id, OPENS, b"", encode_core(r))?;
    }
    if d.pos {
        t.record_put_wide_row(id, RECORD_AT, b"", encode_pos(&r.pos))?;
    }
    let unit = |t: &mut Transaction<'_>, tag, s: &Unit, v: Option<Vec<u8>>| match v {
        Some(v) => t.record_put_row(id, tag, s, b"", v),
        None => t.record_remove_row(id, tag, s, b"").map(drop),
    };
    for s in d.members {
        unit(t, MEMBER, &s, r.members.get(&s).map(|m| vec![byte_of(&CLASSES, &m.class), byte_of(&CLASSES, &m.own), u8::from(m.given)]))?;
    }
    for x in d.shown {
        unit(t, SHOWN, &Unit::Thing(x), r.shown.get(&x).map(|m| m.to_vec()))?;
    }
    for (tag, moved, now) in [(OWING, d.owing, &r.owing), (OPEN, d.open, &r.open), (ASKED, d.asks, &r.asks)] {
        for n in moved {
            match now.contains(&n) {
                true => t.record_put_wide_row(id, tag, &n.0, Vec::new())?,
                false => drop(t.record_remove_wide_row(id, tag, &n.0)?),
            }
        }
    }
    Ok(())
}
