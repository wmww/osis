//! Entries: insert, change and remove one, with every row that goes with it (the blob index, the
//! expiry and tombstone sweeps, usage, charges, the log event) in the caller's transaction, so a
//! crash keeps all of them or none.
//!
//! One set of rules for both parts of the store: `t` is a transaction of the durable store or of
//! the memory store (`Inner::ram`, in memory mode: `t.is_memory()`), which hold the same rows. What
//! differs by part is written here by `t.is_memory()`, and nothing else does: the log (the node
//! log, or the memory log's counter, spec/sync-streams.md §3), where charges add up (a peer's
//! record or a connection's row, or memory: an ephemeral entry's charge goes with its source), a
//! tombstone's lifetime (`TOMBSTONE_LIFETIME`, or `MAX_DRIFT`, spec/sync-ids.md §5), and the total
//! of every sync ID kept unread (the durable caps' alone).

use super::rows::{self, BlobRow, EntryRow, Source, Tombstone, Usage, R, W};
use super::{Env, ENTRY_OVERHEAD, TOMB_OVERHEAD};
use crate::types::{Entry, Result};
use osis_base::format::{MAX_DRIFT_MS, TOMBSTONE_LIFETIME_MS};
use osis_base::{BlobId, SyncId, Time};
use osis_engine::sync::Holding;
use osis_store::{Shred, Transaction};

/// The record row of the bytes charged to a peer (spec/sync-ids.md §5 Peer budget): record-wide,
/// charges are per peer, not per sync ID.
use super::rows::tag::CHARGES;

/// How an entry leaves.
#[derive(Clone, Debug)]
pub(crate) enum Removal {
    /// A tombstone keeps the identical blob out (a verified Delete, the node's own drop).
    Tomb(Tombstone),
    /// Its expiry: every holder removes it alone, so no event and no tombstone.
    Expired,
    /// The caps gave way, or what its connection brought went with it: a deletion event, no
    /// tombstone (fetched again where present).
    Untombed,
}

pub(crate) fn get(t: &mut Transaction<'_>, s: &SyncId, b: &BlobId) -> Result<Option<EntryRow>> {
    let Some(v) = t.get_local(&rows::entry_key(s, b))? else { return Ok(None) };
    let mut r = EntryRow::decode(&v, class_of(t))?;
    r.size = stored_len(t, b)?.unwrap_or(0);
    Ok(Some(r))
}

/// The class of the entries `t`'s part holds.
pub(crate) fn class_of(t: &Transaction<'_>) -> osis_blob::Class {
    if t.is_memory() { osis_blob::Class::Ephemeral } else { osis_blob::Class::Durable }
}

pub(crate) fn to_entry(b: BlobId, r: &EntryRow) -> Entry {
    Entry { blob: b, wrap: r.wrap, stamp: r.stamp, deposited: r.deposited, own: r.own, role: r.role, class: r.class, expires: r.expires }
}

pub(crate) fn tombstone(t: &mut Transaction<'_>, s: &SyncId, b: &BlobId) -> Result<Option<Tombstone>> {
    t.get_local(&rows::tomb_key(s, b))?.map(|v| Tombstone::decode(&v)).transpose()
}

pub(crate) fn usage(t: &mut Transaction<'_>, s: &SyncId) -> Result<Usage> {
    t.get_local(&rows::usage_key(s))?.map_or(Ok(Usage::default()), |v| Usage::decode(&v))
}

/// Writes S's usage, its by-use index row and the unread total with it.
pub(crate) fn put_usage(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, old: Usage, new: Usage) -> Result<()> {
    if old == new {
        return Ok(());
    }
    if old != Usage::default() {
        t.remove_local(&rows::by_use_key(old.bytes, s), Shred::No)?;
    }
    if new == Usage::default() {
        t.remove_local(&rows::usage_key(s), Shred::No)?;
    } else {
        t.put_local(&rows::usage_key(s), &new.encode(), Shred::No)?;
        t.put_local(&rows::by_use_key(new.bytes, s), &[], Shred::No)?;
    }
    // the durable caps' total (`Env::total`); the memory total is summed where read
    if t.is_memory() || env.holding(s) != Some(Holding::Unread) {
        return Ok(());
    }
    if old.fixed() != new.fixed() {
        env.mem.stamps.wrote(&super::UNREAD_FIXED, true);
    }
    if let Some(total) = env.total.as_mut() {
        total.add(&old, false);
        total.add(&new, true);
    }
    Ok(())
}

/// Changes S's usage by `f`.
pub(crate) fn add_usage(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, f: impl FnOnce(&mut Usage)) -> Result<()> {
    let old = usage(t, s)?;
    let mut new = old;
    f(&mut new);
    put_usage(t, env, s, old, new)
}

/// What a row of `key` and `value` bytes holds in the memory part: its bytes, the store's kind
/// byte and `MEM_ROW_COST`.
fn mem_row(key: usize, value: usize) -> u64 {
    (1 + key + value) as u64 + osis_store::MEM_ROW_COST
}

/// The length of a row key of a two-byte prefix, a sync ID and a blob ID.
const ID_KEY: usize = 2 + osis_base::format::TID_LEN + 32;

/// What entry row `r` holds beside its blob's bytes, in the memory part (`memory`) or durably:
/// in memory exactly what it holds there (`Store::memory_held`): its rows (`insert`'s; its name
/// in its blob's row or `X/`, either one row of a sync ID's length), its blob's place, its
/// memory log event; durably `ENTRY_OVERHEAD`.
pub(crate) fn overhead(memory: bool, r: &EntryRow) -> u64 {
    if !memory {
        return ENTRY_OVERHEAD;
    }
    let id = |key: usize| mem_row(key, 0);
    let source = |x: Option<Source>| x.map_or(0, |x| mem_row(rows::source_bytes(x).len() + ID_KEY, 8));
    let optional = r.expires.map_or(0, |_| id(ID_KEY + 8)) + if r.deposited { id(ID_KEY) } else { 0 } + source(r.charged) + source(r.brought);
    mem_row(ID_KEY, r.encode().len()) + id(ID_KEY) + osis_store::MEM_ROW_COST + optional + super::memory::EVENT
}

/// What tombstone `tomb` holds, in the memory part (`memory`, as `overhead`: its rows and its
/// removal event) or durably (`TOMB_OVERHEAD`).
fn tomb_overhead(memory: bool, tomb: &Tombstone) -> u64 {
    if !memory {
        return TOMB_OVERHEAD;
    }
    mem_row(ID_KEY, tomb.encode().len()) + mem_row(ID_KEY + 8, 0) + mem_row(ID_KEY, 0) + super::memory::REMOVAL
}

/// What entry row `r` of blob `b` adds to its sync ID's usage in the memory part (`memory`) or
/// durably: role entries count toward no cap; a deposit waiting for a stamp counts toward the
/// deposit budget too. Its blob counts at what it costs held where that is more than its bytes
/// (`Memory::estimate`, an ephemeral commit's), beside its `overhead`.
pub(crate) fn count(memory: bool, env: &Env<'_>, b: &BlobId, r: &EntryRow, sign: bool) -> impl Fn(&mut Usage) + use<> {
    let held = env.mem.estimate.get(b).copied().unwrap_or(0).max(r.size) + overhead(memory, r);
    let (role, deposited, size) = (r.role, r.deposited, r.size);
    move |u: &mut Usage| {
        let op = |x: &mut u64, n: u64| *x = if sign { x.saturating_add(n) } else { x.saturating_sub(n) };
        if !role {
            op(&mut u.entries, 1);
            op(&mut u.bytes, held);
            op(&mut u.entry_bytes, held);
        }
        if deposited {
            op(&mut u.deposits, 1);
            op(&mut u.deposit_bytes, size);
        }
    }
}

/// Entry `b` of S goes from row `old` to `new`: its charges and S's usage move.
fn recount(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, b: &BlobId, old: &EntryRow, new: &EntryRow) -> Result<()> {
    charge(t, env, old, s, b, false)?;
    charge(t, env, new, s, b, true)?;
    let (out, into) = (count(t.is_memory(), env, b, old, false), count(t.is_memory(), env, b, new, true));
    add_usage(t, env, s, |u| {
        out(u);
        into(u);
    })
}

/// How an entry's log event moves (`log`).
enum Ev {
    Added,
    Deleted,
    /// No event: an expiry serves none, nor does an entry that was never servable.
    Gone,
}

/// Logs `ev` of entry `b` of S in `t`'s part: the node log, or the memory log.
fn log(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, b: &BlobId, ev: Ev) -> Result<()> {
    match (t.is_memory(), ev) {
        (true, Ev::Added) => env.mem.event(s, b, None),
        (true, Ev::Deleted) => env.mem.event(s, b, Some(env.now)),
        (true, Ev::Gone) => env.mem.unlog(s, b),
        (false, Ev::Added) => drop(t.log_added(*s, *b)?),
        (false, Ev::Deleted) => drop(t.log_deleted(*s, *b, env.now.0)?),
        (false, Ev::Gone) => drop(t.log_remove(s, b)?),
    }
    Ok(())
}

/// When a tombstone made at `at` in `t`'s part ends.
fn tomb_ends(t: &Transaction<'_>, at: Time) -> Time {
    Time(at.0.saturating_add(if t.is_memory() { MAX_DRIFT_MS } else { TOMBSTONE_LIFETIME_MS }))
}

/// The sync IDs whose entries in `t`'s part name blob `b`, in order.
pub(crate) fn naming(t: &mut Transaction<'_>, b: &BlobId) -> Result<Vec<SyncId>> {
    let mut out = under(t, rows::BY_BLOB, b)?;
    out.extend(blob_row(t, b)?.first);
    out.sort();
    Ok(out)
}

/// Blob `b`'s row in `t`'s part (`rows::BlobRow`), empty where none is.
pub(crate) fn blob_row(t: &mut Transaction<'_>, b: &BlobId) -> Result<BlobRow> {
    t.get_local(&rows::blob_key(b))?.map_or(Ok(BlobRow::default()), |v| BlobRow::decode(&v))
}

fn put_blob_row(t: &mut Transaction<'_>, b: &BlobId, r: BlobRow) -> Result<()> {
    if r == BlobRow::default() {
        t.remove_local(&rows::blob_key(b), Shred::No)?;
    } else {
        t.put_local(&rows::blob_key(b), &r.encode(), Shred::No)?;
    }
    Ok(())
}

/// An entry of S names blob `b` (none did here): the first in its blob's row, the rest in `X/`.
fn name(t: &mut Transaction<'_>, b: &BlobId, s: &SyncId) -> Result<()> {
    let r = blob_row(t, b)?;
    match r.first {
        None => put_blob_row(t, b, BlobRow { first: Some(*s), ..r }),
        Some(_) => Ok(t.put_local(&rows::by_blob_key(b, s), &[], Shred::No)?),
    }
}

/// S's entry of blob `b` went: a further name takes the blob row's place where it was first.
fn unname(t: &mut Transaction<'_>, b: &BlobId, s: &SyncId) -> Result<()> {
    let r = blob_row(t, b)?;
    if r.first != Some(*s) {
        t.remove_local(&rows::by_blob_key(b, s), Shred::No)?;
        return Ok(());
    }
    let next = under(t, rows::BY_BLOB, b)?.into_iter().next();
    if let Some(n) = &next {
        t.remove_local(&rows::by_blob_key(b, n), Shred::No)?;
    }
    put_blob_row(t, b, BlobRow { first: next, ..r })
}

/// The sync IDs holding a tombstone of blob `b` in `t`'s part.
pub(crate) fn tombed(t: &mut Transaction<'_>, b: &BlobId) -> Result<Vec<SyncId>> {
    under(t, rows::TOMB_BY_BLOB, b)
}

/// The sync IDs a per-blob index (keys `index b s`) lists for `b`.
fn under(t: &mut Transaction<'_>, index: &[u8], b: &BlobId) -> Result<Vec<SyncId>> {
    let rows = t.scan_local(&[index, &b.0].concat(), b"", usize::MAX)?;
    Ok(rows.into_iter().map(|(k, _)| SyncId(k.get(k.len().saturating_sub(osis_base::format::TID_LEN)..).and_then(|x| x.try_into().ok()).unwrap_or_default())).collect())
}

/// Sets what blob `b` costs held past its bytes (`Memory::estimate`) for every entry naming it;
/// nothing where none does.
pub(crate) fn set_estimate(t: &mut Transaction<'_>, env: &mut Env<'_>, b: &BlobId, n: u64) -> Result<()> {
    let mut held = Vec::new();
    for s in naming(t, b)? {
        held.extend(get(t, &s, b)?.map(|r| (s, r)));
    }
    if held.is_empty() {
        return Ok(());
    }
    for (s, r) in &held {
        add_usage(t, env, s, count(t.is_memory(), env, b, r, false))?;
    }
    env.mem.estimate.insert(*b, n);
    for (s, r) in &held {
        add_usage(t, env, s, count(t.is_memory(), env, b, r, true))?;
    }
    Ok(())
}

/// Bytes charged to record `rec` so far.
pub(crate) fn record_charge(t: &mut Transaction<'_>, rec: &osis_store::RecordId) -> Result<u64> {
    t.record_get_wide_row(rec, CHARGES, b"")?.map_or(Ok(0), |v| R::new(&v).u64())
}

/// Bytes charged to connection `c` so far.
pub(crate) fn conn_charge(t: &mut Transaction<'_>, c: crate::types::ConnId) -> Result<u64> {
    t.get_local(&rows::conn_total_key(c))?.map_or(Ok(0), |v| R::new(&v).u64())
}

fn charge(t: &mut Transaction<'_>, env: &mut Env<'_>, r: &EntryRow, s: &SyncId, b: &BlobId, sign: bool) -> Result<()> {
    // who brought an uncharged one, found again when that peer goes (`Store::gone`)
    if let Some(src) = r.brought {
        let k = rows::brought_key(src, s, b);
        if sign {
            t.put_local(&k, &[], Shred::No)?;
        } else {
            t.remove_local(&k, Shred::No)?;
        }
    }
    let Some(src) = r.charged else { return Ok(()) };
    let k = rows::charged_key(src, s, b);
    if sign {
        t.put_local(&k, &r.size.to_be_bytes(), Shred::No)?;
    } else {
        t.remove_local(&k, Shred::No)?;
    }
    let n = |now: u64| if sign { now.saturating_add(r.size) } else { now.saturating_sub(r.size) };
    match (t.is_memory(), src) {
        (true, _) => {
            let c = env.mem.charges.entry(src).or_default();
            *c = n(*c);
            if *c == 0 {
                env.mem.charges.remove(&src);
            }
        }
        (false, Source::Record(rec)) => {
            let n = n(record_charge(t, &rec)?);
            if n == 0 {
                t.record_remove_wide_row(&rec, CHARGES, b"")?;
            } else {
                t.record_put_wide_row(&rec, CHARGES, b"", W::default().u64(n).take())?;
            }
        }
        (false, Source::Conn(c)) => {
            let n = n(conn_charge(t, c)?);
            if n == 0 {
                t.remove_local(&rows::conn_total_key(c), Shred::No)?;
            } else {
                t.put_local(&rows::conn_total_key(c), &n.to_be_bytes(), Shred::No)?;
            }
        }
    }
    Ok(())
}

/// Drops the stamp verdicts of S's entries in `t`'s part naming step `from` or later
/// (`rows::Vouch`): those steps left S's path. O(S's entries), once per cut: a step's recording
/// write losing validity, or a sibling step winning the head.
pub(crate) fn unvouch_from(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, from: u32) -> Result<()> {
    for (k, _) in t.scan_local(&[rows::ENTRY, &s.0].concat(), b"", usize::MAX)? {
        let (_, b) = rows::tail_ids(&k)?;
        if let Some(old) = get(t, s, &b)?
            && old.vouch.is_some_and(|v| v.0 >= from)
        {
            change(t, env, s, &b, &old, EntryRow { vouch: None, ..old.clone() })?;
        }
    }
    Ok(())
}

/// Stores a new entry `row` of S (no entry of `b` there yet), with `bytes` when they come with it.
pub(crate) fn insert(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, b: &BlobId, mut row: EntryRow, bytes: Option<Vec<u8>>) -> Result<()> {
    match &bytes {
        Some(bytes) => super::claims::index(t, s, b, bytes)?,
        None => index_held(t, s, b)?,
    }
    // bytes new here make the other entries naming them servable, before this one names them
    if let Some(bytes) = bytes
        && stored_len(t, b)?.is_none()
    {
        t.put_blob(b, bytes)?;
        bytes_arrived(t, env, b)?;
    }
    row.size = stored_len(t, b)?.unwrap_or(0);
    t.put_local(&rows::entry_key(s, b), &row.encode(), Shred::Yes)?;
    name(t, b, s)?;
    if let Some(at) = row.expires {
        t.put_local(&rows::expiry_key(at, s, b), &[], Shred::No)?;
    }
    if row.deposited {
        t.put_local(&rows::deposited_key(s, b), &[], Shred::No)?;
    }
    env.mem.fed.wrote_added(&(*s, *b), true, true);
    charge(t, env, &row, s, b, true)?;
    add_usage(t, env, s, count(t.is_memory(), env, b, &row, true))?;
    if row.size > 0 {
        log(t, env, s, b, Ev::Added)?;
    }
    Ok(())
}

/// Replaces entry `b`'s row (its wrap, stamp, flags, charge); logs `Added` when what a reader
/// sees of it changed.
pub(crate) fn change(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, b: &BlobId, old: &EntryRow, new: EntryRow) -> Result<()> {
    if *old == new {
        return Ok(());
    }
    recount(t, env, s, b, old, &new)?;
    t.put_local(&rows::entry_key(s, b), &new.encode(), Shred::Yes)?;
    match (old.deposited, new.deposited) {
        (false, true) => t.put_local(&rows::deposited_key(s, b), &[], Shred::No)?,
        (true, false) => drop(t.remove_local(&rows::deposited_key(s, b), Shred::No)?),
        _ => {}
    }
    let seen = (old.wrap, old.stamp, old.deposited) != (new.wrap, new.stamp, new.deposited);
    if seen {
        env.mem.fed.wrote_added(&(*s, *b), true, true);
    }
    if seen && new.size > 0 {
        log(t, env, s, b, Ev::Added)?;
    }
    Ok(())
}

/// Removes entry `b` of S if held (`how` it leaves), and its bytes once nothing references them.
/// With a tombstone, the tombstone is made whether or not the entry was held. Whether it was.
pub(crate) fn remove(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, b: &BlobId, how: Removal) -> Result<bool> {
    let held = get(t, s, b)?;
    // its claim pages go with it, however it left (spec/wire.md §5 Claim pages)
    let pages = match held {
        Some(_) => super::claims::pages_of(t, s, b)?,
        None => Vec::new(),
    };
    if let Some(row) = &held {
        t.remove_local(&rows::entry_key(s, b), Shred::Yes)?;
        unname(t, b, s)?;
        if let Some(at) = row.expires {
            t.remove_local(&rows::expiry_key(at, s, b), Shred::No)?;
        }
        if row.deposited {
            t.remove_local(&rows::deposited_key(s, b), Shred::No)?;
        }
        super::claims::drop_entry(t, s, b)?;
        // a source's refusal stands only for an entry held here (spec/sync-streams.md §4
        // Refused): it goes with the entry, however it left (an expiry serves no event)
        for rec in t.records_with_row(s, rows::tag::REFUSED, &b.0, usize::MAX)? {
            t.record_remove_row(&rec, rows::tag::REFUSED, s, &b.0)?;
        }
        env.mem.fed.wrote_added(&(*s, *b), true, true);
        charge(t, env, row, s, b, false)?;
        add_usage(t, env, s, count(t.is_memory(), env, b, row, false))?;
        let ev = match how {
            Removal::Tomb(_) | Removal::Untombed if row.size > 0 => Ev::Deleted,
            _ => Ev::Gone,
        };
        log(t, env, s, b, ev)?;
        unref(t, env, b)?;
    }
    for p in &pages {
        remove(t, env, s, p, how.clone())?;
    }
    if let Removal::Tomb(tomb) = how {
        put_tomb(t, env, s, b, tomb)?;
    }
    Ok(held.is_some())
}

pub(crate) fn put_tomb(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, b: &BlobId, tomb: Tombstone) -> Result<()> {
    lift(t, env, s, b)?;
    t.put_local(&rows::tomb_at_key(tomb_ends(t, tomb.at), s, b), &[], Shred::No)?;
    t.put_local(&rows::tomb_key(s, b), &tomb.encode(), Shred::No)?;
    t.put_local(&[rows::TOMB_BY_BLOB, &b.0, &s.0].concat(), &[], Shred::No)?;
    let n = tomb_overhead(t.is_memory(), &tomb);
    add_usage(t, env, s, |u| u.bytes = u.bytes.saturating_add(n))
}

/// Removes S's tombstone of `b`, if any; whether there was one.
pub(crate) fn lift(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &SyncId, b: &BlobId) -> Result<bool> {
    let Some(old) = tombstone(t, s, b)? else { return Ok(false) };
    t.remove_local(&rows::tomb_key(s, b), Shred::No)?;
    t.remove_local(&rows::tomb_at_key(tomb_ends(t, old.at), s, b), Shred::No)?;
    t.remove_local(&[rows::TOMB_BY_BLOB, &b.0, &s.0].concat(), Shred::No)?;
    let n = tomb_overhead(t.is_memory(), &old);
    add_usage(t, env, s, |u| u.bytes = u.bytes.saturating_sub(n))?;
    Ok(true)
}

/// Deletes blob `b`'s bytes once no entry of any sync ID names it and the engine holds it no more
/// (spec/sync-ids.md §5: bytes once per node).
pub(crate) fn unref(t: &mut Transaction<'_>, env: &mut Env<'_>, b: &BlobId) -> Result<()> {
    let named = blob_row(t, b)?.first.is_some();
    if !named {
        env.mem.unnamed.wrote_added(b, true, true);
        if t.is_memory() {
            env.mem.estimate.remove(b);
        }
    }
    if named || t.get_local(&rows::engine_key(b))?.is_some() {
        return Ok(());
    }
    t.delete_blob(b);
    Ok(())
}

/// Indexes entry `b` of S's claims (`claims::index`) from its bytes where they are held here.
fn index_held(t: &mut Transaction<'_>, s: &SyncId, b: &BlobId) -> Result<()> {
    if t.is_memory() {
        return Ok(());
    }
    if let Some(bytes) = t.get_blob(b)? {
        super::claims::index(t, s, b, &bytes)?;
    }
    Ok(())
}

/// Bytes of `b` arrived where this part had none (the engine held or made them, an entry came
/// with them): every entry naming `b` becomes servable, under every sync ID (spec/sync-ids.md
/// §5: a blob fetched under one sync ID is taken under every other naming it). An entry's size
/// is its blob's, so its count moves from none to the bytes.
pub(crate) fn bytes_arrived(t: &mut Transaction<'_>, env: &mut Env<'_>, b: &BlobId) -> Result<()> {
    if stored_len(t, b)?.is_none() {
        return Ok(());
    }
    for s in naming(t, b)? {
        index_held(t, &s, b)?;
        if let Some(new) = get(t, &s, b)? {
            recount(t, env, &s, b, &EntryRow { size: 0, ..new.clone() }, &new)?;
            log(t, env, &s, b, Ev::Added)?;
        }
    }
    Ok(())
}

/// Blob `b`'s length where this part has it: its bytes held, or made by the engine on demand
/// (`rows::BlobRow`).
pub(crate) fn stored_len(t: &mut Transaction<'_>, b: &BlobId) -> Result<Option<u64>> {
    if let Some(n) = t.blob_len(b)? {
        return Ok(Some(n));
    }
    made_len(t, b)
}

/// Blob `b`'s length where the engine makes it on demand (`rows::BlobRow`).
pub(crate) fn made_len(t: &mut Transaction<'_>, b: &BlobId) -> Result<Option<u64>> {
    Ok(blob_row(t, b)?.made)
}

/// The engine makes blob `b` (`len` bytes) on demand (`CipherStore::made`): its bytes go unless the
/// engine holds them too, and every entry naming it is servable.
pub(crate) fn made(t: &mut Transaction<'_>, env: &mut Env<'_>, b: &BlobId, len: u64) -> Result<()> {
    // its entries' claim keys, from the bytes before they go
    for s in naming(t, b)? {
        index_held(t, &s, b)?;
    }
    let fresh = stored_len(t, b)?.is_none();
    let r = blob_row(t, b)?;
    put_blob_row(t, b, BlobRow { made: Some(len), ..r })?;
    // bytes never stored here (a blob sealed to be made) are no change to its readers
    if t.get_local(&rows::engine_key(b))?.is_none() && t.blob_len(b)?.is_some() {
        t.delete_blob(b);
    }
    // one no entry names (sealed and never logged) is told as one whose last entry went, so the
    // engine makes it for nobody no more (`Engine::unnamed_blob`)
    if r.first.is_none() {
        env.mem.unnamed.wrote_added(b, true, true);
    }
    if fresh {
        bytes_arrived(t, env, b)?;
    }
    Ok(())
}

/// The engine makes blob `b` no more (`CipherStore::unmade`): `bytes` kept where an entry names
/// it or the engine holds it; with none (the blob gone here), each entry naming it is held
/// without bytes.
pub(crate) fn unmade(t: &mut Transaction<'_>, env: &mut Env<'_>, b: &BlobId, bytes: Option<Vec<u8>>) -> Result<()> {
    let r = blob_row(t, b)?;
    let Some(len) = r.made else { return Ok(()) };
    put_blob_row(t, b, BlobRow { made: None, ..r })?;
    let names = naming(t, b)?;
    match bytes {
        Some(v) if t.blob_len(b)?.is_none() && (!names.is_empty() || t.get_local(&rows::engine_key(b))?.is_some()) => t.put_blob(b, v)?,
        Some(_) => {}
        None if t.blob_len(b)?.is_some() => {}
        None => {
            for s in names {
                if let Some(new) = get(t, &s, b)? {
                    recount(t, env, &s, b, &EntryRow { size: len, ..new.clone() }, &new)?;
                }
            }
        }
    }
    Ok(())
}
