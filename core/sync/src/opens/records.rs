//! Opens' rows in a peer's record (spec/sync-opens.md §3): the record's own state (`acked_pos`,
//! this side's filter generations, the peer's filter's shape), the peer's filter by generation,
//! per sharing point the proofs, the served mark and the open judged from them with its found
//! position, this side's open
//! statements the peer acknowledged, the peer's statements (its opens, and the units it names
//! per open, keyed by unit name so no row keeps a tid), and each member of the shared set (as
//! computed, the index of which records hold a unit). A record in use is held in memory while a
//! connection holds it or it holds an open; its changes are written at the end of the node's step
//! (`Opens::flush`), after streams wrote the positions they move and before the step's sends go.

use super::{Member, Open, OwnFilter, PeerFilter, Proof, RecPos, Record, Service, Shape, Stated};
use crate::types::Unit;
use crate::store::rows::tag::{ASK, FILTER, MEMBER, OPENS, PEER_MOVED, PEER_OPEN, RECORD_AT, SAID, PROVEN, STATED, UNANSWERED};
use osis_base::{Role, Tid};
use osis_proto::Level;
use crate::types::{Credential, RecordId, SourceClass, UnitName};
use osis_store::{Error, Transaction};
use std::collections::BTreeSet;

/// What changed in a record since it was last written.
#[derive(Clone, Debug, Default)]
pub(super) struct Dirty {
    /// Its own state (`OPENS` row).
    pub core: bool,
    /// Taken by a connection: most recently used, naming its proven things.
    pub used: bool,
    /// Members to write as memory holds them.
    pub members: BTreeSet<Unit>,
    /// Opens to write as memory holds them.
    pub opens: BTreeSet<Tid>,
    /// Generations of the peer's filter arrived, each encoded.
    pub filter: Option<Arrived>,
    /// The peer's wanted things to write as memory holds them, by address.
    pub asks: BTreeSet<[u8; 32]>,
    /// The peer's statements to write as memory holds them: its opens, and its units per open.
    pub peer_opens: BTreeSet<Tid>,
    pub said: BTreeSet<(Tid, UnitName)>,
    /// This side's unit statements unanswered (`Record::unanswered`) to write as memory holds
    /// them.
    pub unanswered: BTreeSet<(Tid, UnitName)>,
    /// The peer's head moves told (`Record::moved`) to write as memory holds them.
    pub moved: BTreeSet<Tid>,
    /// What the peer holds of this side's opens (`Record::stated`) to write as memory holds it.
    pub stated: BTreeSet<Tid>,
    /// `proven` and `served` per sharing point to write as memory holds them.
    pub proven: BTreeSet<Tid>,
    /// The record position (`RECORD_AT` row).
    pub pos: bool,
}

/// Generations of the peer's filter arrived (`true`: the first was whole, replacing every row
/// before it), each with its row.
pub(super) type Arrived = (bool, Vec<(u64, Vec<u8>)>);

type Res<T> = std::result::Result<T, Error>;

fn corrupt() -> Error {
    Error::Corrupt("opens record row")
}

struct Rd<'a>(&'a [u8]);

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Res<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or_else(corrupt)?;
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Res<u8> {
        self.take(1)?.first().copied().ok_or_else(corrupt)
    }
    fn u64(&mut self) -> Res<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().map_err(|_| corrupt())?))
    }
    fn a32(&mut self) -> Res<[u8; 32]> {
        self.take(32)?.try_into().map_err(|_| corrupt())
    }
    fn end(&self) -> Res<()> {
        if self.0.is_empty() { Ok(()) } else { Err(corrupt()) }
    }
}

fn encode_core(r: &Record) -> Vec<u8> {
    let mut w = Vec::new();
    let o = &r.own;
    for v in [r.acked_pos, o.generation, o.acked] {
        w.extend_from_slice(&v.to_be_bytes());
    }
    for sh in [o.shape, o.acked_shape] {
        w.push(sh.f);
        for v in [sh.whole, sh.added] {
            w.extend_from_slice(&v.to_be_bytes());
        }
    }
    for v in [o.sent_reach, o.acked_reach] {
        w.extend_from_slice(&v.to_be_bytes());
    }
    match &r.peer {
        Some(p) => {
            w.push(1);
            w.extend_from_slice(&p.generation.to_be_bytes());
            w.push(p.f);
            for v in [p.whole, p.added, p.arrived] {
                w.extend_from_slice(&v.to_be_bytes());
            }
        }
        None => w.push(0),
    }
    w.extend_from_slice(&r.wants_at.to_be_bytes());
    w
}

fn put_at(w: &mut Vec<u8>, at: &osis_proto::RecordAt) {
    w.extend_from_slice(&at.inc);
    w.extend_from_slice(&at.count.to_be_bytes());
}

fn get_at(r: &mut Rd<'_>) -> Res<osis_proto::RecordAt> {
    Ok(osis_proto::RecordAt { inc: r.take(16)?.try_into().map_err(|_| corrupt())?, count: r.u64()? })
}

/// The `RECORD_AT` row: a flag byte (1 own, 2 peer's), own, peer's, then the kept incarnations.
fn encode_pos(p: &RecPos) -> Vec<u8> {
    let mut w = vec![u8::from(p.own.is_some()) | (u8::from(p.peer.is_some()) << 1)];
    for at in p.own.iter().chain(&p.peer).chain(&p.ends) {
        put_at(&mut w, at);
    }
    w
}

fn decode_pos(v: &[u8]) -> Res<RecPos> {
    let mut r = Rd(v);
    let flags = r.u8()?;
    let own = if flags & 1 != 0 { Some(get_at(&mut r)?) } else { None };
    let peer = if flags & 2 != 0 { Some(get_at(&mut r)?) } else { None };
    let mut ends = Vec::new();
    while !r.0.is_empty() {
        ends.push(get_at(&mut r)?);
    }
    Ok(RecPos { own, ends, peer })
}

/// Record `id`'s position as its rows hold it (spec/sync-opens.md §3 Record position).
pub(super) fn pos(t: &mut Transaction<'_>, id: &RecordId) -> Res<RecPos> {
    t.record_get_wide_row(id, RECORD_AT, b"")?.map_or(Ok(RecPos::default()), |v| decode_pos(&v))
}

fn class_byte(c: SourceClass) -> u8 {
    match c {
        SourceClass::Store => 0,
        SourceClass::Reader => 1,
        SourceClass::Stub => 2,
    }
}

fn class_of(b: u8) -> Res<SourceClass> {
    match b {
        0 => Ok(SourceClass::Store),
        1 => Ok(SourceClass::Reader),
        2 => Ok(SourceClass::Stub),
        _ => Err(corrupt()),
    }
}

fn put_opt(w: &mut Vec<u8>, v: Option<u64>) {
    match v {
        Some(p) => {
            w.push(1);
            w.extend_from_slice(&p.to_be_bytes());
        }
        None => w.push(0),
    }
}

fn get_opt(r: &mut Rd<'_>) -> Res<Option<u64>> {
    match r.u8()? {
        0 => Ok(None),
        1 => Ok(Some(r.u64()?)),
        _ => Err(corrupt()),
    }
}

/// A service (spec/sync-opens.md §6 Service): its epochs (count, each 2 sync / 3 read, n and
/// nonce), its claim keys (count, each 32 bytes), its mark.
fn put_service(w: &mut Vec<u8>, sv: &Service) {
    w.extend_from_slice(&(sv.at.len() as u64).to_be_bytes());
    for (role, epoch) in &sv.at {
        w.push(if *role == Role::Read { 3 } else { 2 });
        w.extend_from_slice(&epoch.n().to_be_bytes());
        w.extend_from_slice(epoch.nonce());
    }
    w.extend_from_slice(&(sv.claims.len() as u64).to_be_bytes());
    for k in &sv.claims {
        w.extend_from_slice(k);
    }
    w.extend_from_slice(&sv.mark);
}

fn get_service(r: &mut Rd<'_>) -> Res<Service> {
    let mut at = Vec::new();
    for _ in 0..r.u64()? {
        let role = match r.u8()? {
            2 => Role::Sync,
            3 => Role::Read,
            _ => return Err(corrupt()),
        };
        at.push((role, osis_crypto::Epoch::new(r.u64()?, r.a32()?).map_err(|_| corrupt())?));
    }
    let mut claims = Vec::new();
    for _ in 0..r.u64()? {
        claims.push(r.a32()?);
    }
    Ok(Service { at, claims, mark: r.a32()? })
}

/// A member: its classes and the opens it is shared within (its credential and whether it is
/// outdated are theirs, read back from them).
fn encode_member(m: &Member) -> Vec<u8> {
    let mut w = vec![class_byte(m.class), class_byte(m.own)];
    for p in &m.via {
        w.extend_from_slice(p.as_bytes());
    }
    w
}

fn decode_member(v: &[u8]) -> Res<Member> {
    let mut r = Rd(v);
    let class = class_of(r.u8()?)?;
    let own = class_of(r.u8()?)?;
    let mut via = BTreeSet::new();
    while !r.0.is_empty() {
        via.insert(Tid::from_bytes(r.take(15)?.try_into().map_err(|_| corrupt())?));
    }
    Ok(Member { class, own, by: None, outdated: None, via })
}

fn level_byte(l: Level) -> u8 {
    u8::from(l == Level::Read)
}

/// A `STATED` row: the level acknowledged, or 2 for a statement unanswered.
fn stated_of(v: &[u8]) -> Res<Stated> {
    match v {
        [2] => Ok(Stated::Unknown),
        _ => level_of(v).map(Stated::At),
    }
}

fn level_of(v: &[u8]) -> Res<Level> {
    match v {
        [0] => Ok(Level::Sync),
        [1] => Ok(Level::Read),
        _ => Err(corrupt()),
    }
}

fn tid_of(k: &[u8]) -> Res<Tid> {
    Ok(Tid::from_bytes(k.try_into().map_err(|_| corrupt())?))
}

fn put_credential(w: &mut Vec<u8>, c: Credential) {
    let (tag, k) = match c {
        Credential::SyncProof(k) => (0, k),
        Credential::ClaimKey(k) => (1, k),
        Credential::ReadProof(k) => (2, k),
    };
    w.push(tag);
    w.extend_from_slice(&k);
}

fn get_credential(r: &mut Rd<'_>) -> Res<Credential> {
    Ok(match r.u8()? {
        0 => Credential::SyncProof(r.a32()?),
        1 => Credential::ClaimKey(r.a32()?),
        2 => Credential::ReadProof(r.a32()?),
        _ => return Err(corrupt()),
    })
}

fn put_key(w: &mut Vec<u8>, k: Option<[u8; 32]>) {
    match k {
        Some(k) => {
            w.push(1);
            w.extend_from_slice(&k);
        }
        None => w.push(0),
    }
}

fn get_key(r: &mut Rd<'_>) -> Res<Option<[u8; 32]>> {
    match r.u8()? {
        0 => Ok(None),
        1 => Ok(Some(r.a32()?)),
        _ => Err(corrupt()),
    }
}

/// A sharing point's `proven`, `served` and open, one row (what a record read at a take reads
/// per sharing point): 0 or 1 then the served mark; the open's length (0: none) then the open;
/// then each proof: its credential, its bound key, 1 shown or 0 tested, its claimant keyset's
/// key.
fn encode_proven(proven: &BTreeSet<Proof>, served: Option<&[u8; 32]>, open: Option<&Open>) -> Vec<u8> {
    let mut w = Vec::new();
    match served {
        Some(m) => {
            w.push(1);
            w.extend_from_slice(m);
        }
        None => w.push(0),
    }
    let o = open.map(encode_open).unwrap_or_default();
    w.extend_from_slice(&(o.len() as u64).to_be_bytes());
    w.extend_from_slice(&o);
    for x in proven {
        put_credential(&mut w, x.by);
        put_key(&mut w, x.bound);
        w.push(u8::from(x.shown));
        put_key(&mut w, x.holder);
    }
    w
}

/// A `PROVEN` row read: the proofs, the served mark, the open.
type ProvenRow = (BTreeSet<Proof>, Option<[u8; 32]>, Option<Open>);

fn decode_proven(v: &[u8]) -> Res<ProvenRow> {
    let mut r = Rd(v);
    let served = match r.u8()? {
        0 => None,
        1 => Some(r.a32()?),
        _ => return Err(corrupt()),
    };
    let n = usize::try_from(r.u64()?).map_err(|_| corrupt())?;
    let open = if n == 0 { None } else { Some(decode_open(r.take(n)?)?) };
    let mut out = BTreeSet::new();
    while !r.0.is_empty() {
        let by = get_credential(&mut r)?;
        let bound = get_key(&mut r)?;
        let shown = match r.u8()? {
            0 => false,
            1 => true,
            _ => return Err(corrupt()),
        };
        out.insert(Proof { by, bound, shown, holder: get_key(&mut r)? });
    }
    if out.is_empty() {
        return Err(corrupt());
    }
    Ok((out, served, open))
}

/// An open: its level, its whole credential (0 none, 1 then it), read whole, its service; its
/// found position; relist.
fn encode_open(o: &Open) -> Vec<u8> {
    let mut w = vec![level_byte(o.level)];
    match o.whole {
        None => w.push(0),
        Some(c) => {
            w.push(1);
            put_credential(&mut w, c);
        }
    }
    w.push(u8::from(o.read_whole));
    put_service(&mut w, &o.service);
    put_opt(&mut w, o.found);
    w.push(u8::from(o.relist));
    w
}

fn decode_open(v: &[u8]) -> Res<Open> {
    let mut r = Rd(v);
    let level = level_of(r.take(1)?)?;
    let whole = match r.u8()? {
        0 => None,
        1 => Some(get_credential(&mut r)?),
        _ => return Err(corrupt()),
    };
    let read_whole = r.u8()? == 1;
    let service = get_service(&mut r)?;
    let found = get_opt(&mut r)?;
    let relist = r.u8()? == 1;
    r.end()?;
    Ok(Open { level, whole, read_whole, service, found, relist })
}

/// Whether record `id`'s rows hold an open (a start follows such a record).
pub(super) fn has_open(t: &mut Transaction<'_>, id: &RecordId) -> Res<bool> {
    for (_, v) in t.record_wide_rows(id, PROVEN)? {
        let mut r = Rd(&v);
        if r.u8()? == 1 {
            r.take(32)?;
        }
        if r.u64()? != 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Record `id` as its rows hold it: none once it is gone. O(its members, and with `filter` its
/// filter's entries: what a connection taking it needs; without, the peer filter is left unheld,
/// read at a take).
pub(super) fn load(t: &mut Transaction<'_>, id: &RecordId, filter: bool) -> Res<Option<Record>> {
    let Some(rec) = t.record(id)? else { return Ok(None) };
    let mut r = Record::new(rec.r, rec.named, true);
    r.told = false;
    if let Some(v) = t.record_get_wide_row(id, OPENS, b"")? {
        let mut d = Rd(&v);
        r.acked_pos = d.u64()?;
        let (generation, acked) = (d.u64()?, d.u64()?);
        let mut shape = || -> Res<Shape> { Ok(Shape { f: d.u8()?, whole: d.u64()?, added: d.u64()? }) };
        let (shape, acked_shape) = (shape()?, shape()?);
        r.own = OwnFilter { generation, acked, shape, acked_shape, sent_reach: d.u64()?, acked_reach: d.u64()? };
        if d.u8()? == 1 {
            let generation = d.u64()?;
            let f = d.u8()?;
            r.peer = Some(PeerFilter { generation, f, whole: d.u64()?, added: d.u64()?, arrived: d.u64()?, values: Default::default(), held: filter });
        }
        r.wants_at = d.u64()?;
        d.end()?;
    }
    r.pos = pos(t, id)?;
    if let Some(p) = r.peer.as_mut().filter(|_| filter) {
        p.values = std::sync::Arc::new(filter_values(t, id, p.f)?);
    }
    for (k, v) in t.record_wide_rows(id, PROVEN)? {
        let p = tid_of(&k)?;
        let (proven, served, open) = decode_proven(&v)?;
        r.proven.insert(p, proven);
        if let Some(m) = served {
            r.served.insert(p, m);
        }
        if let Some(o) = open {
            r.opens.insert(p, o);
        }
    }
    for (k, _) in t.record_wide_rows(id, ASK)? {
        r.asks.insert(k.as_slice().try_into().map_err(|_| corrupt())?);
    }
    for (k, v) in t.record_wide_rows(id, STATED)? {
        r.stated.insert(tid_of(&k)?, stated_of(&v)?);
    }
    for (k, v) in t.record_wide_rows(id, PEER_OPEN)? {
        r.peer_opens.insert(tid_of(&k)?, level_of(&v)?);
    }
    for (k, _) in t.record_wide_rows(id, PEER_MOVED)? {
        r.moved.insert(tid_of(&k)?);
    }
    // not in memory yet: what reads its statements reads them once it comes in (`insert_record`)
    let unread = osis_base::memo::Stamps::default();
    for (k, v) in t.record_wide_rows(id, SAID)? {
        let (p, n) = k.split_at_checked(15).ok_or_else(corrupt)?;
        let name = UnitName(n.try_into().map_err(|_| corrupt())?);
        r.set_said(tid_of(p)?, name, Some(class_of(*v.first().ok_or_else(corrupt)?)?), &unread);
    }
    for (k, _) in t.record_wide_rows(id, UNANSWERED)? {
        let (p, n) = k.split_at_checked(15).ok_or_else(corrupt)?;
        r.set_unanswered(tid_of(p)?, UnitName(n.try_into().map_err(|_| corrupt())?), true);
    }
    let ps: BTreeSet<Tid> = r.opens.keys().chain(r.stated.keys()).copied().collect();
    for p in ps {
        r.restate(p);
    }
    for (s, _, v) in t.record_tag_rows(id, MEMBER)? {
        let mut m = decode_member(&v)?;
        if let Some((by, outdated)) = super::derive(&r.opens, &m.via, &s, (m.class, m.own)) {
            (m.by, m.outdated) = (by, outdated);
        }
        r.members.insert(s, m);
    }
    Ok(Some(r))
}

/// The entries of record `id`'s peer filter of width `f`, as its rows hold them.
pub(super) fn filter_values(t: &mut Transaction<'_>, id: &RecordId, f: u8) -> Res<osis_proto::filter::Beacons> {
    let end = 1u64.checked_shl(u32::from(f)).unwrap_or(u64::MAX);
    let mut values = osis_proto::filter::Beacons::default();
    for (_, v) in t.record_wide_rows(id, FILTER)? {
        let mut run = osis_proto::filter::Run::default();
        run.extend_from_gcs(&v, 0, end).map_err(|_| corrupt())?;
        values.add(run);
    }
    Ok(values)
}

/// Record `id`'s `acked_pos` as its rows hold it (0 before its own state is written).
pub(super) fn acked_pos(t: &mut Transaction<'_>, id: &RecordId) -> Res<u64> {
    match t.record_get_wide_row(id, OPENS, b"")? {
        Some(v) => Rd(&v).u64(),
        None => Ok(0),
    }
}

/// Writes what changed of record `id` (held as `r`).
pub(super) fn write(t: &mut Transaction<'_>, id: &RecordId, r: &Record, d: Dirty) -> Res<()> {
    if d.used {
        t.record_used(id, &r.named)?;
    }
    if let Some((whole, gens)) = d.filter {
        if whole {
            for (k, _) in t.record_wide_rows(id, FILTER)? {
                t.record_remove_wide_row(id, FILTER, &k)?;
            }
        }
        for (g, v) in gens {
            t.record_put_wide_row(id, FILTER, &g.to_be_bytes(), v)?;
        }
    }
    if d.core {
        t.record_put_wide_row(id, OPENS, b"", encode_core(r))?;
    }
    if d.pos {
        t.record_put_wide_row(id, RECORD_AT, b"", encode_pos(&r.pos))?;
    }
    for p in d.opens.union(&d.proven) {
        match r.proven.get(p) {
            Some(x) => t.record_put_wide_row(id, PROVEN, p.as_bytes(), encode_proven(x, r.served.get(p), r.opens.get(p)))?,
            None => drop(t.record_remove_wide_row(id, PROVEN, p.as_bytes())?),
        }
    }
    for a in d.asks {
        match r.asks.contains(&a) {
            true => t.record_put_wide_row(id, ASK, &a, Vec::new())?,
            false => drop(t.record_remove_wide_row(id, ASK, &a)?),
        }
    }
    for p in d.stated {
        match r.stated.get(&p) {
            Some(Stated::At(l)) => t.record_put_wide_row(id, STATED, p.as_bytes(), vec![level_byte(*l)])?,
            Some(Stated::Unknown) => t.record_put_wide_row(id, STATED, p.as_bytes(), vec![2])?,
            None => drop(t.record_remove_wide_row(id, STATED, p.as_bytes())?),
        }
    }
    for p in d.peer_opens {
        match r.peer_opens.get(&p) {
            Some(l) => t.record_put_wide_row(id, PEER_OPEN, p.as_bytes(), vec![level_byte(*l)])?,
            None => drop(t.record_remove_wide_row(id, PEER_OPEN, p.as_bytes())?),
        }
    }
    for p in d.moved {
        match r.moved.contains(&p) {
            true => t.record_put_wide_row(id, PEER_MOVED, p.as_bytes(), Vec::new())?,
            false => drop(t.record_remove_wide_row(id, PEER_MOVED, p.as_bytes())?),
        }
    }
    for (p, n) in d.said {
        let k = [p.as_bytes().as_slice(), &n.0].concat();
        match r.said_of(&p, &n) {
            Some(c) => t.record_put_wide_row(id, SAID, &k, vec![class_byte(c)])?,
            None => drop(t.record_remove_wide_row(id, SAID, &k)?),
        }
    }
    for (p, n) in d.unanswered {
        let k = [p.as_bytes().as_slice(), &n.0].concat();
        match r.unanswered.get(&p).is_some_and(|x| x.contains(&n)) {
            true => t.record_put_wide_row(id, UNANSWERED, &k, Vec::new())?,
            false => drop(t.record_remove_wide_row(id, UNANSWERED, &k)?),
        }
    }
    for s in d.members {
        match r.members.get(&s) {
            Some(m) => t.record_put_row(id, MEMBER, &s, b"", encode_member(m))?,
            None => drop(t.record_remove_row(id, MEMBER, &s, b"")?),
        }
    }
    Ok(())
}
