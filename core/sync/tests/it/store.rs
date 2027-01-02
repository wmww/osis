//! The store per unit alone (osis_sync::store): one test per rule of spec/sync-store.md §5-§6 and
//! spec/sync-streams.md §3 it implements, crash and reopen at every durable write of an operation, and its
//! costs counted at n and 10n. It judges no stamp and no grants: those are its caller's.

use osis_base::format::{MAX_DRIFT_MS, TOMBSTONE_LIFETIME_MS};
use osis_base::{BlobId, Tid, Time};
use osis_blob::{Class, DeleteItem, Prefix, Stamp, Unit, Wrap};
use osis_crypto::{OPEN_WRAP_LEN, SeededRng, WRAP_LEN};
use osis_engine::sync::Holding;
use osis_proto::Code;
use osis_store::{Fault, Faults, MemoryBackend, MemoryRoot, NodeEvent, RecordId};
use crate::harness::{Alone, writer};
use osis_sync::Store;
use osis_sync::store::{Source, Stand};
use osis_sync::types::{ConnId, Entry};
use std::collections::BTreeSet;

/// One simulated device: the store reopens over it after a crash.
struct Dev {
    backend: MemoryBackend,
    root: MemoryRoot,
    faults: Faults,
}

impl Dev {
    fn new() -> Dev {
        let faults = Faults::new();
        Dev { backend: MemoryBackend::with_faults(faults.clone()), root: MemoryRoot::with_faults(faults.clone()), faults }
    }
    fn open(&self) -> Store {
        Store::open(crate::harness::alone(&self.backend, &self.root), Box::new(SeededRng::from_u64(7))).unwrap()
    }
}

/// What an entry's stamp adds to what it counts toward a cap.
const SIG: u64 = osis_crypto::SIGNATURE_LEN as u64;

fn caps(policy: &[(&str, u64)]) -> osis_engine::sync::Caps {
    osis_engine::sync::Caps { policy: policy.iter().map(|(k, v)| (k.to_string(), *v)).collect(), ..Default::default() }
}

/// How the node syncs exactly `units` from now on.
fn syncs(st: &mut Store, units: &[(Unit, Holding)]) {
    let gone = st.syncs().into_keys().filter(|s| !units.iter().any(|(u, _)| u == s)).map(|s| (s, None));
    let moved: Vec<_> = gone.chain(units.iter().map(|(s, h)| (*s, Some(*h)))).collect();
    st.set_holdings(&moved).unwrap();
}

/// A kept unit, and a thing unit.
fn unit(n: u8) -> Unit {
    Unit::Kept(Tid::from_bytes([n; 24]))
}

fn thing(n: u8) -> Unit {
    Unit::Thing(Tid::from_bytes([n; 24]))
}

/// A fresh device keeping `unit(10)` in a blind store.
fn one_kept() -> (Dev, Unit, Store) {
    let (dev, s) = (Dev::new(), unit(10));
    let mut st = dev.open();
    syncs(&mut st, &[(s, Holding::Kept)]);
    (dev, s, st)
}

/// A blob of `class` with `n` bytes of payload and `expiry`.
fn blob(n: usize, class: Class, expiry: Option<u64>) -> (BlobId, Vec<u8>) {
    let mut rng = SeededRng::from_u64(n as u64 ^ 0x5eed ^ expiry.unwrap_or(0));
    let p = Prefix::new([n as u8; 16], expiry.map(Time)).unwrap().with_class(class);
    let (_, bytes) = osis_blob::frame(&p, &vec![n as u8; n], &mut rng).unwrap();
    (osis_blob::blob_id(&bytes), bytes)
}

fn wrap(n: u8) -> Wrap {
    Wrap::Sealed([n; WRAP_LEN])
}

/// An entry of `b` under `s`, stamped by writer 1; `role`: a role entry, which no one stamps.
fn entry(s: &Unit, b: BlobId, role: bool) -> Entry {
    let wrap = if role { Wrap::Open([1; OPEN_WRAP_LEN]) } else { wrap(1) };
    let stamp = (!role).then(|| Stamp::sign(&writer(1), &s.name(), &b, &wrap, &mut osis_crypto::SeededRng::from_u64(0)).unwrap());
    Entry { blob: b, wrap, stamp, own: false, class: Class::Durable, expires: None }
}

/// Writer 1's delete of `b`.
fn del(s: &Unit, b: BlobId, salt: Option<[u8; 16]>) -> DeleteItem {
    DeleteItem::sign(&writer(1), &s.name(), &[0; 32], b, salt, &mut osis_crypto::SeededRng::from_u64(0)).unwrap()
}

/// The store's answer to `items`, each taken by its caller's judgement.
fn delete(st: &mut Store, s: &Unit, items: &[DeleteItem]) -> Vec<Code> {
    st.take_delete(s, items, &mut |_, _| true).unwrap()
}

fn events_of(st: &Store, s: &Unit) -> Vec<NodeEvent> {
    st.read_sync(s, 0, usize::MAX - 1).unwrap().events.into_iter().map(|e| e.event).collect()
}

// promise: store-verifies
// spec/sync-store.md §6 Taking an entry: a node keeping S in a blind store refuses an expired blob (7), an
// oversized one (3), bytes of another blob (2), and takes the rest as it came, stamp and wrap
#[test]
fn entries_refused_and_taken() {
    let (_dev, s, mut st) = one_kept();
    let (b, bytes) = blob(100, Class::Durable, None);
    let good = entry(&s, b, false);
    st.settle_at(Time(500)).unwrap();
    let (xb, xbytes) = blob(101, Class::Durable, Some(400));
    assert_eq!(st.take(&s, &entry(&s, xb, false), xbytes.clone(), &Alone).unwrap(), Code::EXPIRED);
    assert_eq!(st.take(&s, &good, xbytes, &Alone).unwrap(), Code::MALFORMED);
    assert_eq!(st.take(&s, &Entry { blob: BlobId([1; 32]), ..good.clone() }, vec![0; osis_base::format::MAX_BLOB + 1], &Alone).unwrap(), Code::TOO_LARGE);
    assert_eq!(st.take(&s, &good, bytes.clone(), &Alone).unwrap(), Code::OK);
    assert_eq!(st.entry(&s, &b).unwrap().unwrap(), good);
    assert_eq!(st.kept_bytes(&b).unwrap().unwrap(), bytes);
}

// spec/sync-opens.md §4 Wanted: a wanted thing's unit takes its grants alone, and no delete; a unit read or not
// held takes nothing a peer brings this way
#[test]
fn a_wanted_unit_takes_role_entries_alone() {
    let (_dev, s, mut st) = one_kept();
    let (b, x) = blob(100, Class::Durable, None);
    let (c, y) = blob(101, Class::Durable, None);
    for (h, role, plain, deleted) in [(Some(Holding::Wanted), Code::OK, Code::DECLINED, Code::DECLINED), (Some(Holding::Read), Code::DECLINED, Code::DECLINED, Code::DECLINED), (None, Code::DECLINED, Code::DECLINED, Code::UNKNOWN_UNIT)] {
        st.shred(&s).unwrap();
        st.set_holdings(&[(s, h)]).unwrap();
        assert_eq!(st.take(&s, &entry(&s, b, true), x.clone(), &Alone).unwrap(), role, "a role entry, held {h:?}");
        assert_eq!(st.take(&s, &entry(&s, c, false), y.clone(), &Alone).unwrap(), plain, "another, held {h:?}");
        assert_eq!(delete(&mut st, &s, &[del(&s, b, None)]), [deleted]);
    }
}

// promise: holding-deletes-nothing
// spec/sync-store.md §6 Delete: an item is judged by its caller's grants, given the stamp of the entry it names;
// a role entry is never deleted, whoever signs; one refused changes nothing, and the rest are judged alone
#[test]
fn a_delete_goes_as_its_caller_judges_but_never_of_a_role_entry() {
    let (_dev, s, mut st) = one_kept();
    let bs: Vec<_> = (0..3).map(|n| blob(100 + n, Class::Durable, None)).collect();
    for (i, (b, x)) in bs.iter().enumerate() {
        st.take(&s, &entry(&s, *b, i == 2), x.clone(), &Alone).unwrap();
    }
    let items: Vec<DeleteItem> = bs.iter().map(|(b, _)| del(&s, *b, None)).collect();
    let mut asked = Vec::new();
    let codes = st.take_delete(&s, &items, &mut |d, stamp| {
        asked.push((d.blob, stamp.cloned()));
        d.blob != bs[0].0
    });
    assert_eq!(codes.unwrap(), [Code::REFUSED, Code::OK, Code::REFUSED]);
    assert_eq!(asked, [0, 1].map(|i| (bs[i].0, entry(&s, bs[i].0, false).stamp)), "judged with the stamp the entry bears");
    assert_eq!([0, 1, 2].map(|i| st.entry(&s, &bs[i].0).unwrap().is_some()), [true, false, true]);
}


// spec/sync-opens.md §5 (Positions): what S's sources showed counts only under
// the class it was shown under, so S whose class moves while held (raised to read: an entry it
// refused keeping S in a blind store they show no more; or lowered) is fetched anew (`anew_feed`); a first
// holding or a unit held as it was is not.
#[test]
fn a_class_move_fetches_s_anew() {
    let dev = Dev::new();
    let (s, r) = (unit(10), thing(11));
    let mut st = dev.open();
    syncs(&mut st, &[(s, Holding::Kept)]);
    let mut anew = st.anew_feed().0;
    syncs(&mut st, &[(s, Holding::Kept), (r, Holding::Read)]);
    assert!(anew.added().is_empty(), "nothing moved");
    syncs(&mut st, &[(s, Holding::Read), (r, Holding::Read)]);
    assert_eq!(anew.added(), vec![s], "raised: fetched anew");
    syncs(&mut st, &[(s, Holding::Kept), (r, Holding::Read)]);
    assert_eq!(anew.added(), vec![s], "lowered: fetched anew");
}

// spec/sync-store.md §6 (role entries; caps at a node keeping S in a blind store): a role entry is taken outside S's caps, other
// entries past the caps are refused for room (12).
#[test]
fn role_entries_pass_the_caps() {
    let (_dev, s, mut st) = one_kept();
    st.set_caps(&caps(&[("entries", 1)]));
    let (b1, x1) = blob(100, Class::Durable, None);
    let (b2, x2) = blob(101, Class::Durable, None);
    let (b3, x3) = blob(102, Class::Durable, None);
    assert_eq!(st.take(&s, &entry(&s, b1, false), x1, &Alone).unwrap(), Code::OK);
    assert_eq!(st.take(&s, &entry(&s, b2, false), x2, &Alone).unwrap(), Code::STORAGE_CAP);
    assert_eq!(st.take(&s, &entry(&s, b3, true), x3, &Alone).unwrap(), Code::OK, "a role entry");
    assert_eq!(st.usage(&s).unwrap().0.entries, 1, "role entries count toward no cap");
}

// spec/sync-streams.md §4 (Full: the room of the cap that refused grows as an entry leaves,
// under S or another unit): S refused by the store's total stays full until the total has
// room for the entry it refused; here tombstones (which no give-way removes) leaving at their
// lifetime make it, with no cap moving. Room judged by what moved, not per call.
#[test]
fn a_total_refusal_ends_as_room_for_it_frees() {
    let (_dev, s, mut st) = one_kept();
    for n in 0..3 {
        let (b, x) = blob(200 + n, Class::Durable, None);
        assert_eq!(st.take(&s, &entry(&s, b, false), x, &Alone).unwrap(), Code::OK);
        assert_eq!(delete(&mut st, &s, &[del(&s, b, None)]), [Code::OK]);
    }
    let (b, x) = blob(300, Class::Durable, None);
    let used = st.usage(&s).unwrap().0.bytes;
    st.set_caps(&caps(&[("total_bytes", used + x.len() as u64 + SIG)]));
    assert_eq!(st.take(&s, &entry(&s, b, false), x.clone(), &Alone).unwrap(), Code::STORAGE_CAP);
    assert!(st.waits_room(&s));
    let judged = || osis_base::costs::take().into_iter().filter(|(n, ..)| *n == "store: room judged").map(|(.., c)| c).sum::<u64>();
    judged();
    assert!(st.room_grew(&Alone).unwrap().is_empty(), "no room yet");
    assert_eq!(judged(), 1, "judged once it is full");
    for _ in 0..5 {
        assert!(st.room_grew(&Alone).unwrap().is_empty());
    }
    assert_eq!(judged(), 0, "nothing moved: nothing judged");
    st.settle_at(Time(TOMBSTONE_LIFETIME_MS + 1)).unwrap();
    assert_eq!(st.room_grew(&Alone).unwrap(), vec![s], "the tombstones left: room for it");
    assert!(!st.waits_room(&s));
    assert_eq!(st.take(&s, &entry(&s, b, false), x, &Alone).unwrap(), Code::OK);
}

// spec/sync-streams.md §4 (Full: once a cap that refused has that room): a total's room counts
// what give-way frees, as the take does. S refused by the durable total (tombstones filling it)
// stays full no longer once they leave, though another unit kept in a blind store took entries into the
// freed room first: S's entry now gives way to them. Likewise the memory total: an ephemeral
// entry larger than it ends its wait once the total rises past it, whatever other units
// hold in memory.
#[test]
fn a_total_counts_give_way_as_room() {
    let dev = Dev::new();
    let (s, o) = (unit(10), unit(11));
    let mut st = dev.open();
    syncs(&mut st, &[(s, Holding::Kept)]);
    syncs(&mut st, &[(s, Holding::Kept), (o, Holding::Kept)]);
    for n in 0..3 {
        let (b, x) = blob(200 + n, Class::Durable, None);
        assert_eq!(st.take(&s, &entry(&s, b, false), x, &Alone).unwrap(), Code::OK);
        assert_eq!(delete(&mut st, &s, &[del(&s, b, None)]), [Code::OK]);
    }
    let (b, x) = blob(300, Class::Durable, None);
    let used = st.usage(&s).unwrap().0.bytes + st.usage(&o).unwrap().0.bytes;
    let caps = |total: u64, memory: u64| caps(&[("total_bytes", total), ("memory_total", memory)]);
    st.set_caps(&caps(used + x.len() as u64 + SIG, 1000 + SIG));
    assert_eq!(st.take(&s, &entry(&s, b, false), x.clone(), &Alone).unwrap(), Code::STORAGE_CAP);
    st.settle_at(Time(TOMBSTONE_LIFETIME_MS + 1)).unwrap();
    let (ob, ox) = blob(150, Class::Durable, None);
    assert_eq!(st.take(&o, &entry(&o, ob, false), ox, &Alone).unwrap(), Code::OK, "o fills the freed room");
    assert_eq!(st.room_grew(&Alone).unwrap(), vec![s], "o's entry gives way: room for S's");
    assert_eq!(st.take(&s, &entry(&s, b, false), x, &Alone).unwrap(), Code::OK);
    assert!(st.entry(&o, &ob).unwrap().is_none(), "o gave way");

    let exp = Some(TOMBSTONE_LIFETIME_MS + 10 * MAX_DRIFT_MS);
    let eph = |sid: &Unit, n: usize| {
        let (b, x) = blob(n, Class::Ephemeral, exp);
        (b, Entry { class: Class::Ephemeral, expires: exp.map(Time), ..entry(sid, b, false) }, x)
    };
    let (_, big, bx) = eph(&s, 1200);
    assert_eq!(st.take(&s, &big, bx.clone(), &Alone).unwrap(), Code::STORAGE_CAP, "larger than the memory total");
    let (_, small, sx) = eph(&o, 400);
    assert_eq!(st.take(&o, &small, sx, &Alone).unwrap(), Code::OK);
    st.set_caps(&caps(u64::MAX, bx.len() as u64 + 300 + SIG));
    assert_eq!(st.room_grew(&Alone).unwrap(), vec![s], "o's memory gives way: room for S's");
    assert_eq!(st.take(&s, &big, bx, &Alone).unwrap(), Code::OK);
    assert!(st.entry(&o, &small.blob).unwrap().is_none(), "o gave way");

    // o's tombstones, which no give-way frees, leave the durable total as o is held read
    for n in [160, 161] {
        let (ob, ox) = blob(n, Class::Durable, None);
        assert_eq!(st.take(&o, &entry(&o, ob, false), ox, &Alone).unwrap(), Code::OK);
        assert_eq!(delete(&mut st, &o, &[del(&o, ob, None)]), [Code::OK]);
    }
    let (b, x) = blob(310, Class::Durable, None);
    let o_fixed = st.usage(&o).unwrap().0.bytes;
    assert!(o_fixed >= 256, "o's tombstones");
    let su = st.usage(&s).unwrap().0;
    st.set_caps(&caps(su.bytes - su.entry_bytes + o_fixed + x.len() as u64 + SIG, u64::MAX));
    assert_eq!(st.take(&s, &entry(&s, b, false), x.clone(), &Alone).unwrap(), Code::STORAGE_CAP);
    assert!(st.room_grew(&Alone).unwrap().is_empty());
    syncs(&mut st, &[(s, Holding::Kept), (o, Holding::Read)]);
    assert_eq!(st.room_grew(&Alone).unwrap(), vec![s], "o left the total: room for S's");
    assert_eq!(st.take(&s, &entry(&s, b, false), x, &Alone).unwrap(), Code::OK);
}

// spec/sync-streams.md §4 (Full: no longer full once the latest expiry of an entry a cap refused
// passed): no cap moves, yet S is full no longer once every entry it refused expired, the clock
// past the latest one a wake (`next_wake`), across a restart; an entry refused with no expiry
// keeps it full.
#[test]
fn full_ends_once_what_it_refused_expired() {
    for (restart, forever) in [(false, false), (true, false), (false, true)] {
        let (dev, s, mut st) = one_kept();
        let used = st.usage(&s).unwrap().0.bytes;
        let caps = caps(&[("bytes", used + 100)]);
        st.set_caps(&caps);
        for (n, exp) in [(300, Some(20_000)), (301, Some(10_000)), (302, if forever { None } else { Some(15_000) })] {
            let (b, x) = blob(n, Class::Durable, exp);
            assert_eq!(st.take(&s, &entry(&s, b, false), x, &Alone).unwrap(), Code::STORAGE_CAP);
        }
        if restart {
            drop(st);
            st = dev.open();
            syncs(&mut st, &[(s, Holding::Kept)]);
            st.set_caps(&caps);
        }
        assert!(st.room_grew(&Alone).unwrap().is_empty() && st.waits_room(&s));
        assert_eq!(st.next_wake(), (!forever).then_some(Time(20_000)), "woken at the latest expiry");
        st.settle_at(Time(19_999)).unwrap();
        assert!(st.room_grew(&Alone).unwrap().is_empty(), "one it refused not expired");
        st.settle_at(Time(20_000)).unwrap();
        assert_eq!(st.room_grew(&Alone).unwrap(), if forever { vec![] } else { vec![s] }, "restart: {restart}, forever: {forever}");
        assert_eq!(st.waits_room(&s), forever);
    }
}

// spec/sync-streams.md §4 (Full): the deletion of an entry S does not hold, shown at a source, ends full, durably
// with a pull from the start (`anew_feed` after a restart); while S is not full it moves nothing.
#[test]
fn full_ends_as_what_it_refused_may_be_gone() {
    for restart in [false, true] {
        let (dev, s, mut st) = one_kept();
        let used = st.usage(&s).unwrap().0.bytes;
        let caps = caps(&[("bytes", used + 100)]);
        st.set_caps(&caps);
        let mut anew = st.anew_feed().0;
        assert!(!st.refused_may_be_gone(&s).unwrap() && anew.added().is_empty(), "not full");
        let (b, x) = blob(300, Class::Durable, None);
        assert_eq!(st.take(&s, &entry(&s, b, false), x, &Alone).unwrap(), Code::STORAGE_CAP);
        assert!(st.refused_may_be_gone(&s).unwrap());
        if restart {
            drop(st);
            st = dev.open();
            syncs(&mut st, &[(s, Holding::Kept)]);
            st.set_caps(&caps);
            anew = st.anew_feed().0;
        }
        assert!(!st.waits_room(&s));
        assert_eq!(anew.added(), vec![s], "restart: {restart}");
    }
}

// promise: peer-word-bounded
// spec/sync-store.md §6 (an item whose entry is not held): a Delete of an entry not held changes
// nothing, and is answered 0. So a peer adds no row for a blob this node does not hold.
#[test]
fn delete_of_an_entry_not_held_changes_nothing() {
    let (_dev, s, mut st) = one_kept();
    let (b, x) = blob(100, Class::Durable, None);
    let (never, _) = blob(101, Class::Durable, None);
    st.take(&s, &entry(&s, b, false), x, &Alone).unwrap();
    let del = |b| del(&s, b, None);
    let before = st.usage(&s).unwrap().0;
    assert_eq!(delete(&mut st, &s, &[del(never)]), [Code::OK]);
    assert!(st.tombstone(&s, &never).unwrap().is_none(), "no tombstone for a blob never held");
    assert_eq!(st.usage(&s).unwrap().0, before);
    assert_eq!(delete(&mut st, &s, &[del(b), del(b)]), [Code::OK, Code::OK], "a repeat is idempotent");
    // an ephemeral entry's tombstone is in memory (§5): a repeat finds it there
    let (e, ex) = blob(102, Class::Ephemeral, Some(10 * MAX_DRIFT_MS));
    st.take(&s, &entry(&s, e, false), ex, &Alone).unwrap();
    assert_eq!(delete(&mut st, &s, &[del(e)]), [Code::OK]);
    assert_eq!(delete(&mut st, &s, &[del(e)]), [Code::OK], "a repeat of an ephemeral entry's Delete is idempotent");
}

// spec/sync-store.md §6 (Delete: an item naming a salt is taken only for a blob whose prefix
// bears it): a piece's delete naming a salt its blob does not bear (a freed link of one thing to
// another thing's piece) is answered 0 and removes nothing; naming the salt it bears, it goes.
// Reads the blob's first `SALT_END` bytes alone.
#[test]
fn a_delete_naming_a_salt_takes_only_a_blob_bearing_it() {
    let (_dev, s, mut st) = one_kept();
    let (b, x) = blob(10_000, Class::Durable, None);
    st.take(&s, &entry(&s, b, false), x.clone(), &Alone).unwrap();
    let del = |salt| del(&s, b, Some(salt));
    let other = [0xee; 16];
    assert_ne!(osis_blob::prefix_salt(&x), Some(other));
    osis_base::costs::take();
    assert_eq!(delete(&mut st, &s, &[del(other)]), [Code::OK]);
    assert!(st.entry(&s, &b).unwrap().is_some(), "kept: not the piece the delete names");
    assert!(st.tombstone(&s, &b).unwrap().is_none());
    let read: u64 = osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "store blob bytes read").map(|(.., n)| n).sum();
    assert_eq!(read, osis_blob::SALT_END as u64, "the salt alone read");
    assert_eq!(delete(&mut st, &s, &[del(osis_blob::prefix_salt(&x).unwrap())]), [Code::OK]);
    assert!(st.entry(&s, &b).unwrap().is_none(), "deleted: the piece it names");
}

// spec/sync-store.md §6 (Delete): checking a Delete naming no salt reads nothing of the blob:
// one signature by a head write key over the unit and blob ID (counted at n and 10n).
#[test]
fn delete_reads_no_blob_bytes() {
    let read = |n: usize| {
        let (_dev, s, mut st) = one_kept();
        let (b, x) = blob(n, Class::Durable, None);
        st.take(&s, &entry(&s, b, false), x, &Alone).unwrap();
        osis_base::costs::take();
        assert_eq!(delete(&mut st, &s, &[del(&s, b, None)]), [Code::OK]);
        osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "store blob bytes read").map(|(.., n)| n).sum::<u64>()
    };
    assert_eq!((read(10_000), read(100_000)), (0, 0), "no blob bytes read");
}

// spec/sync-store.md §6 (Expiry): at the prefix's expiry every node deletes the entry outright: no
// tombstone, and no event in the log (spec/wire.md §11.2: expiry produces no event).
#[test]
fn expiry_leaves_no_tombstone() {
    let (_dev, s, mut st) = one_kept();
    let (b, x) = blob(100, Class::Durable, Some(1000));
    st.take(&s, &entry(&s, b, false), x, &Alone).unwrap();
    assert_eq!(st.next_wake(), Some(Time(1000)));
    st.settle_at(Time(1000)).unwrap();
    assert!(st.entry(&s, &b).unwrap().is_none());
    assert!(st.tombstone(&s, &b).unwrap().is_none());
    assert!(st.kept_bytes(&b).unwrap().is_none());
    assert_eq!(events_of(&st, &s), [NodeEvent::Began(s)]);
}

// spec/sync.md §2 (Work in proportion to change), spec/sync-store.md §6 (Expiry): settling the time
// reads only what is due: entries expiring later and tombstones younger than their lifetime cost
// it nothing, at n as at 10n of them.
#[test]
fn settling_the_time_reads_only_what_is_due() {
    let rows = |n: usize| {
        let (_dev, s, mut st) = one_kept();
        for i in 0..n {
            let (b, x) = blob(100 + i, Class::Durable, Some(10_000 + i as u64));
            st.take(&s, &entry(&s, b, false), x, &Alone).unwrap();
            let (b, x) = blob(100 + n + i, Class::Durable, None);
            st.take(&s, &entry(&s, b, false), x, &Alone).unwrap();
            delete(&mut st, &s, &[del(&s, b, None)]);
        }
        osis_base::costs::take();
        st.settle_at(Time(500)).unwrap();
        osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "store rows read").map(|(.., n)| n).sum::<u64>()
    };
    let (small, large) = (rows(10), rows(100));
    assert_eq!(small, large, "rows read settling the time with 10 and 100 rows not due");
}

// spec/sync-store.md §5 (Tombstones), spec/sync-store.md §6 (stamp refusals): a tombstone is kept
// `TOMBSTONE_LIFETIME` (taking the blob again is refused, 6), then the blob ID may come back.
#[test]
fn tombstones_end_after_their_lifetime() {
    let (_dev, s, mut st) = one_kept();
    let (b, x) = blob(100, Class::Durable, None);
    let e = entry(&s, b, false);
    st.take(&s, &e, x.clone(), &Alone).unwrap();
    delete(&mut st, &s, &[del(&s, b, None)]);
    st.settle_at(Time(TOMBSTONE_LIFETIME_MS - 1)).unwrap();
    assert_eq!(st.take(&s, &e, x.clone(), &Alone).unwrap(), Code::TOMBSTONED);
    st.settle_at(Time(TOMBSTONE_LIFETIME_MS)).unwrap();
    assert_eq!(st.take(&s, &e, x, &Alone).unwrap(), Code::OK);
}

// spec/sync-store.md §5 (Across units): a blob's bytes, held once per node, are deleted when no
// unit references them (nor the engine); a blob fetched under one unit is taken under every
// other held unit whose entries name it.
#[test]
fn bytes_once_per_node() {
    let dev = Dev::new();
    let (s1, s2) = (thing(10), thing(40));
    let mut st = dev.open();
    syncs(&mut st, &[(s1, Holding::Read), (s2, Holding::Read)]);
    let (b, x) = blob(100, Class::Durable, None);
    let e = Entry { blob: b, wrap: wrap(1), stamp: None, own: true, class: Class::Durable, expires: None };
    assert_eq!(st.log(&s2, e.clone(), None).unwrap(), Code::OK);
    assert_eq!(events_of(&st, &s2), [NodeEvent::Began(s2)], "no bytes: not servable");
    assert_eq!(st.log(&s1, e.clone(), Some(x.clone())).unwrap(), Code::OK);
    assert_eq!(events_of(&st, &s2), [NodeEvent::Began(s2), NodeEvent::Added(s2, b)], "taken under the other unit naming it");
    // s2 named it first: its name goes, s1's stays
    st.drop_entry(&s2, &b, Vec::new()).unwrap();
    assert_eq!(st.kept_bytes(&b).unwrap().unwrap(), x, "still named under s1");
    assert_eq!(st.naming(&b).unwrap(), [s1]);
    // the engine holds it too
    let door = st.cipher();
    {
        let mut tx = door.begin();
        tx.hold(&b, x.clone(), false).unwrap();
        tx.commit().unwrap();
    }
    st.drop_entry(&s1, &b, Vec::new()).unwrap();
    assert!(st.kept_bytes(&b).unwrap().is_some(), "the engine still holds it");
    {
        let mut tx = door.begin();
        tx.release(&b).unwrap();
        tx.commit().unwrap();
    }
    assert!(st.kept_bytes(&b).unwrap().is_none());
}

// spec/sync-store.md §5 (Across units): ephemeral entries and their tombstones are held in memory
// only and lost at a restart; relay-only blobs are never held. Ephemeral tombstones last
// `MAX_DRIFT`.
#[test]
fn ephemeral_entries_live_in_memory() {
    let (dev, s, mut st) = one_kept();
    let (d, dx) = blob(90, Class::Durable, None);
    assert_eq!(st.take(&s, &entry(&s, d, false), dx.clone(), &Alone).unwrap(), Code::OK);
    let (b, x) = blob(100, Class::Ephemeral, Some(10 * MAX_DRIFT_MS));
    let (b2, x2) = blob(110, Class::Ephemeral, Some(10 * MAX_DRIFT_MS));
    // every ephemeral operation below writes nothing durable: taking, the engine holding and
    // releasing, a verified Delete, the node's own drop, the sweep
    dev.faults.forbid_writes(true);
    assert_eq!(st.take(&s, &entry(&s, b, false), x.clone(), &Alone).unwrap(), Code::OK);
    assert_eq!(st.take(&s, &entry(&s, b2, false), x2.clone(), &Alone).unwrap(), Code::OK);
    let door = st.cipher();
    {
        let mut tx = door.begin();
        tx.hold(&b, x.clone(), true).unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(delete(&mut st, &s, &[del(&s, b2, None)]), vec![Code::OK]);
    let before = st.usage(&s).unwrap().1.bytes;
    st.drop_entry(&s, &b, Vec::new()).unwrap();
    assert!(st.kept_bytes(&b).unwrap().is_some(), "the engine still holds it in memory");
    {
        // released by a transaction working on durable data: it goes from memory all the same
        let mut tx = door.begin();
        tx.release(&b).unwrap();
        tx.commit().unwrap();
    }
    assert!(st.kept_bytes(&b).unwrap().is_none(), "released from memory");
    // spec/sync-store.md §6: a tombstone's overhead counts toward the caps
    let after = st.usage(&s).unwrap().1.bytes;
    assert!(after > 0 && after < before - 100, "the entry left; what counts now is the two tombstones");
    {
        // spec/sync-judgement.md §4 Dropped bodies: never received again ends the node's own
        // tombstones only; a verified Delete's stays
        let mut tx = door.begin();
        tx.unreceived(&b).unwrap();
        tx.unreceived(&b2).unwrap();
        tx.commit().unwrap();
    }
    assert!(st.tombstone(&s, &b).unwrap().is_none(), "the own drop's tombstone ended");
    assert!(st.tombstone(&s, &b2).unwrap().is_some_and(|t| t.deleted), "the Delete's stays");
    assert_eq!(st.take(&s, &entry(&s, b2, false), x2.clone(), &Alone).unwrap(), Code::TOMBSTONED);
    st.settle_at(Time(MAX_DRIFT_MS)).unwrap();
    assert_eq!(st.take(&s, &entry(&s, b2, false), x2, &Alone).unwrap(), Code::OK, "its tombstone lasted MAX_DRIFT");
    assert_eq!(dev.faults.forbidden(), 0, "no durable write");
    dev.faults.forbid_writes(false);
    assert_eq!(st.read_memory(&s, 0, 10).0.iter().filter(|e| e.2).count(), 1);
    assert!(st.read_sync(&s, 0, 10).unwrap().events.iter().all(|e| !matches!(e.event, NodeEvent::Added(_, x) if x != d)), "no position names an ephemeral entry");
    drop(door);
    drop(st);
    let st = dev.open();
    assert!(st.entry(&s, &b2).unwrap().is_none() && st.kept_bytes(&b2).unwrap().is_none(), "lost at a restart");
    assert!(st.entry(&s, &d).unwrap().is_some() && st.kept_bytes(&d).unwrap() == Some(dx), "the durable entry stays");
    let (r, rx) = blob(60, Class::Relay, Some(10));
    let mut st = Dev::new().open();
    syncs(&mut st, &[(s, Holding::Kept)]);
    assert_eq!(st.take(&s, &entry(&s, r, false), rx, &Alone).unwrap(), Code::DECLINED, "relay-only is never held");
}

// spec/sync-store.md §5 (Caps), §6 (Caps at a node keeping S in a blind store): caps count only the units
// kept in a blind store; an ephemeral entry past S's memory cap is refused (12); at the total cap the sync
// ID using most gives way, its oldest entries deleted with no tombstone.
#[test]
fn caps_govern_kept_units_and_the_largest_gives_way() {
    let dev = Dev::new();
    let (s1, s2, r) = (unit(10), unit(40), thing(70));
    let mut st = dev.open();
    syncs(&mut st, &[(s1, Holding::Kept), (s2, Holding::Kept), (r, Holding::Read)]);
    for _s in [&s1, &s2] {
    }
    st.set_caps(&caps(&[("total_bytes", 12_000 + 5 * SIG), ("memory_bytes", 1500 + SIG)]));
    let mut first = None;
    for i in 0..4 {
        let (b, x) = blob(2000 + i, Class::Durable, None);
        assert_eq!(st.take(&s1, &entry(&s1, b, false), x, &Alone).unwrap(), Code::OK);
        first.get_or_insert(b);
    }
    let first = first.unwrap();
    let (b, x) = blob(2500, Class::Durable, None);
    assert_eq!(st.take(&s2, &entry(&s2, b, false), x, &Alone).unwrap(), Code::OK);
    assert!(st.entry(&s1, &first).unwrap().is_none(), "s1, using most, gave way: its oldest entry");
    assert!(st.tombstone(&s1, &first).unwrap().is_none(), "with no tombstone");
    // a read unit takes nothing from the room
    let (rb, rx) = blob(14_000, Class::Durable, None);
    let e = Entry { blob: rb, wrap: wrap(1), stamp: None, own: true, class: Class::Durable, expires: None };
    assert_eq!(st.log(&r, e, Some(rx)).unwrap(), Code::OK);
    assert_eq!(st.entries(&s1).unwrap().len(), 3);
    let (eb, ex) = blob(1600, Class::Ephemeral, Some(MAX_DRIFT_MS));
    assert_eq!(st.take(&s1, &entry(&s1, eb, false), ex, &Alone).unwrap(), Code::STORAGE_CAP, "past S's memory cap");
    // r kept in a blind store from now: counted again, it passes the total and, using most, gives way
    syncs(&mut st, &[(s1, Holding::Kept), (s2, Holding::Kept), (r, Holding::Kept)]);
    assert!(st.settle_total(&Alone).unwrap());
    assert!(st.entry(&r, &rb).unwrap().is_none(), "r gave way");
    assert_eq!(st.entries(&s1).unwrap().len(), 3, "within the total again: nothing else went");
}

// spec/sync-streams.md §3 (Node log): one log over every unit; a read of members skips the
// others; a join reads one unit alone.
#[test]
fn log_reads_by_member() {
    let dev = Dev::new();
    let (s1, s2) = (unit(10), unit(40));
    let mut st = dev.open();
    syncs(&mut st, &[(s1, Holding::Kept), (s2, Holding::Kept)]);
    let mut bs = Vec::new();
    for i in 0..3 {
        let (b, x) = blob(100 + i, Class::Durable, None);
        st.take(&s1, &entry(&s1, b, false), x.clone(), &Alone).unwrap();
        st.take(&s2, &entry(&s2, b, false), x, &Alone).unwrap();
        bs.push(b);
    }
    let only1 = st.read_log(|u| *u == s1, 0, 100).unwrap();
    assert!(!only1.more);
    assert_eq!(only1.events.len(), 4, "s1's began event and three entries");
    assert!(only1.events.iter().all(|e| e.event.unit() == s1));
    delete(&mut st, &s1, &[del(&s1, bs[0], None)]);
    let join = st.read_sync(&s2, 0, 100).unwrap();
    assert_eq!(join.events.len(), 4);
    let next = st.read_log(|u| [s1, s2].contains(u), only1.pos, 100).unwrap();
    assert!(next.events.len() == 1, "after the cursor: the delete only");
}

// spec/sync-judgement.md §5: the stand of "logged again once" and the deletes seen at a source
// live in its record, durably, until `TOMBSTONE_LIFETIME`; toward a peer with no record they last
// the connection.
#[test]
fn stands_live_in_the_record() {
    let (dev, s, mut st) = one_kept();
    let rec = st.with_tx(|t| t.record_create([1; 32], &[1; 32])).unwrap();
    let stand = Stand { at: Time(5), logged: BlobId([2; 32]), ground: 3 };
    let (src, conn) = (Source::Record(rec), Source::Conn(ConnId(9)));
    st.set_stand(src, &s, b"body", Some(&stand)).unwrap();
    st.set_stand(conn, &s, b"body", Some(&stand)).unwrap();
    st.saw_deleted(src, &s, &BlobId([3; 32])).unwrap();
    drop(st);
    let mut st = dev.open();
    syncs(&mut st, &[(s, Holding::Kept)]);
    assert_eq!(st.stand(src, &s, b"body").unwrap(), Some(stand.clone()), "a restart is no change of ground");
    assert!(st.seen_deleted(src, &s, &BlobId([3; 32])).unwrap());
    assert_eq!(st.stand(conn, &s, b"body").unwrap(), None, "the connection's went with the start");
    let held = st.memory_held();
    st.set_stand(conn, &s, b"body", Some(&stand)).unwrap();
    st.saw_deleted(conn, &s, &BlobId([3; 32])).unwrap();
    st.gone(Source::Conn(ConnId(9))).unwrap();
    assert_eq!(st.stand(conn, &s, b"body").unwrap(), None, "and with its close");
    assert_eq!(st.memory_held(), held, "with its rows' aging rows: memory holds nothing of it");
    st.set_stand(conn, &s, b"body", Some(&stand)).unwrap();
    st.settle_at(Time(TOMBSTONE_LIFETIME_MS + 5)).unwrap();
    assert_eq!(st.stand(src, &s, b"body").unwrap(), None, "aged out");
    assert_eq!(st.stand(conn, &s, b"body").unwrap(), None, "a connection's too, however long it lasts");
    assert!(!st.seen_deleted(src, &s, &BlobId([3; 32])).unwrap());
}

// spec/sync-set.md §3 (leaving), spec/sync-opens.md §3: shredding S drops every row of it (its
// entries' wraps, tombstones, path, log events) and S from every record, and frees bytes no other
// unit names.
#[test]
fn shred_drops_everything_of_s() {
    let (_dev, s, mut st) = one_kept();
    let (b, x) = blob(100, Class::Durable, None);
    st.take(&s, &entry(&s, b, false), x, &Alone).unwrap();
    let (b2, x2) = blob(101, Class::Durable, None);
    st.take(&s, &entry(&s, b2, false), x2, &Alone).unwrap();
    delete(&mut st, &s, &[del(&s, b2, None)]);
    let rec = st.with_tx(|t| t.record_create([1; 32], &[1; 32])).unwrap();
    st.saw_deleted(Source::Record(rec), &s, &b2).unwrap();
    let conn = Source::Conn(ConnId(4));
    let held = st.memory_held();
    st.saw_deleted(conn, &s, &b2).unwrap();
    // opens' rejoin rows in the record: S's go, another unit's stay
    let other = Unit::Kept(Tid::from_bytes([7; 24]));
    st.with_tx(|t| {
        t.record_put_row(&rec, b'O', &s, b"k", vec![1])?;
        t.record_put_row(&rec, b'O', &other, b"k", vec![1])
    })
    .unwrap();
    st.set_first_synced(&s).unwrap();
    assert!(st.first_synced(&s).unwrap());
    st.shred(&s).unwrap();
    assert!(!st.first_synced(&s).unwrap(), "S's first sync goes with it (spec/sync-streams.md §5)");
    assert!(st.with_tx(|t| t.record_get_row(&rec, b'O', &s, b"k")).unwrap().is_none(), "S's rows in every record go");
    assert!(st.with_tx(|t| t.record_get_row(&rec, b'O', &other, b"k")).unwrap().is_some());
    assert!(st.entries(&s).unwrap().is_empty());
    assert!(st.tombstone(&s, &b2).unwrap().is_none() && st.kept_bytes(&b).unwrap().is_none());
    assert!(events_of(&st, &s).is_empty());
    assert_eq!(st.usage(&s).unwrap().0, osis_sync::store::Usage::default());
    assert!(!st.seen_deleted(Source::Record(rec), &s, &b2).unwrap());
    assert!(!st.seen_deleted(conn, &s, &b2).unwrap(), "a connection's rows of S go too");
    assert_eq!(st.memory_held(), held, "with their aging rows");
}

/// Every kind of durable store operation, each one transaction: what peers bring (an entry, a role entry, a
/// Delete), the node's own judgement (log, drop, lift, unlog),
/// the rows `read` keeps in a source's record, the sweeps (the caps giving way, expiry, tombstones
/// and record rows ending) and leaving S.
const OPS: usize = 13;

fn ops(st: &mut Store, s: &Unit, rec: RecordId, step: usize) {
    let b = |i: usize| blob(100 + i, Class::Durable, Some(5_000));
    let code = match step {
        0 => st.take(s, &entry(s, b(0).0, false), b(0).1, &Alone).unwrap(),
        1 => st.take(s, &entry(s, b(1).0, true), b(1).1, &Alone).unwrap(),
        2 => delete(st, s, &[del(s, b(0).0, None)])[0],
        3 => {
            let e = Entry { own: true, expires: Some(Time(5_000)), ..entry(s, b(3).0, false) };
            st.log(s, e, Some(b(3).1)).unwrap()
        }
        4 => code_of(st.drop_entry(s, &b(3).0, b"note".to_vec()).unwrap()),
        5 => code_of(st.lift_tombstone(s, &b(3).0).unwrap()),
        6 => code_of(st.unlog_entry(s, &b(1).0).unwrap()),
        7 => code_of(st.set_stand(Source::Record(rec), s, b"body", Some(&Stand { at: Time(0), logged: b(7).0, ground: 0 })).is_ok()),
        8 => code_of(st.saw_deleted(Source::Record(rec), s, &b(8).0).is_ok()),
        9 => st.take(s, &entry(s, b(9).0, false), b(9).1, &Alone).unwrap(),
        10 => {
            // the total cap gives way: S's oldest entries go
            st.set_caps(&caps(&[("total_bytes", 1)]));
            let acted = st.settle_total(&Alone).unwrap();
            st.set_caps(&Default::default());
            code_of(acted)
        }
        11 => code_of(st.settle_at(Time(TOMBSTONE_LIFETIME_MS + 2_000)).unwrap()),
        _ => code_of(st.shred(s).is_ok()),
    };
    assert_eq!(code, Code::OK, "op {step}");
}

fn code_of(ok: bool) -> Code {
    if ok { Code::OK } else { Code::REFUSED }
}

/// What the store holds of S that a reader observes: entries, tombstones, events, bytes,
/// usage, and the rows `read` keeps of S in `rec`.
fn observe(st: &Store, s: &Unit, rec: RecordId, n: usize) -> String {
    let mut out = format!("{:?}\n{:?}\n", st.entries(s).unwrap(), events_of(st, s));
    for i in 0..n {
        let (b, _) = blob(100 + i, Class::Durable, Some(5_000));
        out += &format!("{:?} {:?}\n", st.tombstone(s, &b).unwrap(), st.kept_bytes(&b).unwrap().map(|v| v.len()));
    }
    out += &format!("{:?}", st.usage(s).unwrap().0);
    let b8 = blob(108, Class::Durable, Some(5_000)).0;
    out += &format!("\n{:?} {:?}", st.stand(Source::Record(rec), s, b"body").unwrap(), st.seen_deleted(Source::Record(rec), s, &b8).unwrap());
    // the record's bytes: its rows
    out += &format!(" {}", st.clone().with_tx(|t| t.records_total()).unwrap());
    out
}

// spec/sync-streams.md §3 (Durability), spec/sync-store.md §5 (the store is the truth for
// ciphertext): a crash at any durable write of an operation leaves the store as before it or as
// after it, never between (an entry without its event, a removal without its tombstone).
#[test]
fn crash_at_every_write_is_before_or_after() {
    let s = unit(10);
    // a store holding S with a peer's record
    let start = |dev: &Dev| {
        let mut st = dev.open();
        syncs(&mut st, &[(s, Holding::Kept)]);
        let rec = st.with_tx(|t| t.record_create([1; 32], &[1; 32])).unwrap();
        (st, rec)
    };
    // the store after `ops` 0..n, reopened over its device
    let reopened = |n: usize| {
        let dev = Dev::new();
        let (mut st, rec) = start(&dev);
        for i in 0..n {
            ops(&mut st, &s, rec, i);
        }
        drop(st);
        let mut st = dev.open();
        syncs(&mut st, &[(s, Holding::Kept)]);
        observe(&st, &s, rec, OPS)
    };
    for step in 0..OPS {
        let (before, after) = (reopened(step), reopened(step + 1));
        assert_ne!(before, after, "step {step} changes what a reader observes");
        let dev = Dev::new();
        let (mut st, rec) = start(&dev);
        for i in 0..step {
            ops(&mut st, &s, rec, i);
        }
        let w0 = dev.faults.writes();
        ops(&mut st, &s, rec, step);
        let writes = dev.faults.writes() - w0;
        assert!(writes > 0, "step {step} writes durably");
        drop(st);
        for k in 0..writes {
            let dev = Dev::new();
            let (mut st, rec) = start(&dev);
            for i in 0..step {
                ops(&mut st, &s, rec, i);
            }
            dev.faults.at(k, Fault::Crash);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ops(&mut st, &s, rec, step)));
            drop(st);
            dev.faults.revive();
            let mut st = dev.open();
            syncs(&mut st, &[(s, Holding::Kept)]);
            let got = observe(&st, &s, rec, OPS);
            assert!(got == before || got == after, "step {step}, crash at write {k} of {writes} (ran: {}):\n{got}\nbefore:\n{before}\nafter:\n{after}", r.is_ok());
        }
    }
}

/// Rows read by `f`, counted (`osis_base::costs`).
fn rows_read(f: impl FnOnce()) -> u64 {
    osis_base::costs::take();
    f();
    osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "store rows read").map(|(.., n)| n).sum()
}

/// A store with `n` entries under each of `others` other units and `k` under S.
fn filled(n: usize, k: usize) -> (Store, Unit, u64) {
    let dev = Dev::new();
    let s = unit(10);
    let others: Vec<Unit> = (0..2).map(|i| unit(40 + 30 * i)).collect();
    let mut st = dev.open();
    let set: Vec<(Unit, Holding)> = others.iter().chain([&s]).map(|o| (*o, Holding::Kept)).collect();
    syncs(&mut st, &set);
    for (j, o) in others.iter().enumerate() {
        for i in 0..n {
            let (b, x) = blob(1000 + i + j * 100_000, Class::Durable, None);
            st.take(o, &entry(o, b, false), x, &Alone).unwrap();
        }
    }
    let cursor = st.read_log(|u| *u == s, 0, usize::MAX - 1).unwrap().pos;
    for i in 0..k {
        let (b, x) = blob(500_000 + i, Class::Durable, Some(1_000));
        st.take(&s, &entry(&s, b, false), x, &Alone).unwrap();
    }
    (st, s, cursor)
}

// spec/sync-streams.md §3 (Node log), §4 (Joining): a listing from a cursor costs the events after
// it, and a join from the start costs S's own events: neither grows with what the rest of the
// log holds (counted at n and 10n).
#[test]
fn log_reads_cost_what_they_return() {
    let (small, s, c) = filled(20, 5);
    let (large, _, c10) = filled(200, 5);
    let m = BTreeSet::from([s]);
    let a = rows_read(|| assert_eq!(small.read_log(|u| m.contains(u), c, 100).unwrap().events.len(), 5));
    let b = rows_read(|| assert_eq!(large.read_log(|u| m.contains(u), c10, 100).unwrap().events.len(), 5));
    assert!(a > 0);
    assert_eq!(a, b, "a listing from a cursor: {a} rows at n, {b} at 10n");
    let a = rows_read(|| assert_eq!(small.read_sync(&s, 0, 100).unwrap().events.len(), 6));
    let b = rows_read(|| assert_eq!(large.read_sync(&s, 0, 100).unwrap().events.len(), 6));
    assert_eq!(a, b, "a join from the start: {a} rows at n, {b} at 10n");
}

// spec/sync-store.md §5 (deleted when no unit references them; tombstones), §6 (expiry): removing an entry, and expiring one, costs the same however many
// entries the store holds (counted at n and 10n).
#[test]
fn removal_and_expiry_cost_alike_at_any_size() {
    let (mut small, s, _) = filled(20, 3);
    let (mut large, _, _) = filled(200, 3);
    let one = |st: &mut Store| {
        let (b, _) = blob(500_000, Class::Durable, Some(1_000));
        rows_read(|| assert_eq!(delete(st, &s, &[del(&s, b, None)]), [Code::OK]))
    };
    let (a, b) = (one(&mut small), one(&mut large));
    assert_eq!(a, b, "a delete with its blob's reference check: {a} rows at n, {b} at 10n");
    let a = rows_read(|| assert!(small.settle_at(Time(1_000)).unwrap()));
    let b = rows_read(|| assert!(large.settle_at(Time(1_000)).unwrap()));
    assert_eq!(a, b, "expiring two entries: {a} rows at n, {b} at 10n");
    let a = rows_read(|| assert!(small.settle_at(Time(TOMBSTONE_LIFETIME_MS + 1_000)).unwrap()));
    let b = rows_read(|| assert!(large.settle_at(Time(TOMBSTONE_LIFETIME_MS + 1_000)).unwrap()));
    assert_eq!(a, b, "ending a tombstone: {a} rows at n, {b} at 10n");
}

// The store's reads are memo-safe (notes/sync-store.md): an `Effects` value over S's entries (durable and
// ephemeral) is due exactly when a write moves what it read, and never for writes elsewhere.
#[test]
fn store_values_are_due_when_their_rows_move() {
    use osis_base::memo::Effects;
    osis_base::memo::check_effects(false);
    let (_dev, s, mut st) = one_kept();
    let mut lists: Effects<Unit, Vec<Entry>> = Effects::new("test entries");
    lists.want(s);
    let settle = |lists: &mut Effects<Unit, Vec<Entry>>, st: &Store| {
        for k in lists.due() {
            lists.settle(&k, || st.entries(&k).unwrap());
        }
    };
    settle(&mut lists, &st);
    for (n, class, ends) in [(100, Class::Durable, None), (101, Class::Ephemeral, Some(10 * MAX_DRIFT_MS))] {
        assert!(lists.due().is_empty());
        let (b, x) = blob(n, class, ends);
        st.take(&s, &entry(&s, b, false), x, &Alone).unwrap();
        assert_eq!(lists.due(), [s], "{class:?} entry added under S");
        settle(&mut lists, &st);
    }
    let other = unit(40);
    syncs(&mut st, &[(s, Holding::Kept), (other, Holding::Kept)]);
    let (o, ox) = blob(102, Class::Durable, None);
    st.take(&other, &entry(&other, o, false), ox, &Alone).unwrap();
    assert!(lists.due().is_empty(), "writes under another unit");
}


// spec/sync-status.md §2 (a node records each such report): a source's report that an own entry is held elsewhere is
// recorded durably on the entry, kept across a restart and while the entry is, and a relogging
// keeps it; it goes with the entry.
#[test]
fn held_elsewhere_kept_while_the_entry_is() {
    let (dev, s, mut st) = one_kept();
    let (b, bytes) = blob(40, Class::Durable, None);
    assert_eq!(st.take(&s, &entry(&s, b, false), bytes.clone(), &Alone).unwrap(), Code::OK);
    assert!(!st.elsewhere(&s, &b).unwrap());
    st.set_elsewhere(&s, &b).unwrap();
    assert!(st.elsewhere(&s, &b).unwrap());
    let mut st = dev.open();
    syncs(&mut st, &[(s, Holding::Kept)]);
    assert!(st.elsewhere(&s, &b).unwrap(), "durable");
    assert_eq!(st.take(&s, &entry(&s, b, false), bytes, &Alone).unwrap(), Code::OK);
    assert!(st.elsewhere(&s, &b).unwrap(), "taking it again keeps the record");
    assert_eq!(st.log(&s, Entry { own: true, ..entry(&s, b, false) }, None).unwrap(), Code::OK);
    assert!(st.entry(&s, &b).unwrap().unwrap().own && st.elsewhere(&s, &b).unwrap(), "relogging it keeps the record");
    assert!(st.drop_entry(&s, &b, Vec::new()).unwrap());
    assert!(!st.elsewhere(&s, &b).unwrap(), "gone with the entry");
}

// spec/history.md §12 (Forgetting: no delete of one of its blobs within `TOMBSTONE_LIFETIME`): the
// units holding a tombstone of a blob are known by the blob, from the drop until the tombstone
// is lifted or ends.
#[test]
fn a_blobs_tombstones_are_known_by_the_blob_until_they_end() {
    let dev = Dev::new();
    let (s1, s2) = (thing(1), thing(2));
    let mut st = dev.open();
    syncs(&mut st, &[(s1, Holding::Read), (s2, Holding::Read)]);
    let (b, x) = blob(100, Class::Durable, None);
    let e = Entry { blob: b, wrap: wrap(1), stamp: None, own: true, class: Class::Durable, expires: None };
    assert_eq!(st.log(&s1, e.clone(), Some(x)).unwrap(), Code::OK);
    assert_eq!(st.log(&s2, e, None).unwrap(), Code::OK);
    assert!(st.tombstoned_under(&b).unwrap().is_empty());
    st.drop_entry(&s1, &b, Vec::new()).unwrap();
    st.drop_entry(&s2, &b, Vec::new()).unwrap();
    let mut both = vec![s1, s2];
    both.sort();
    assert_eq!(st.tombstoned_under(&b).unwrap(), both);
    st.lift_tombstone(&s1, &b).unwrap();
    assert_eq!(st.tombstoned_under(&b).unwrap(), vec![s2]);
    st.settle_at(Time(TOMBSTONE_LIFETIME_MS + 1)).unwrap();
    assert!(st.tombstoned_under(&b).unwrap().is_empty(), "ended with its tombstone");
}

// spec/sync-streams.md §5 (a blob waited for): the pages of a body taken by the store before anything waited for
// them are handed to the engine once the commit that links them waits for them, though the follow began before
// the commit came. Fails without the handover: the commit waits for good.
#[test]
fn a_blob_held_before_it_is_wanted_is_handed_over() {
    let clock = || std::sync::Arc::new(osis_base::ManualClock::new(Time(1_700_000_000_000)));
    let rng = || Box::new(SeededRng::from_u64(1));
    let [store, blobs] = osis_store::Store::create_parts(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), Default::default(), &mut *rng()).unwrap();
    let mut p = osis_engine::Engine::create(store, osis_store::BlobArea::new(blobs, rng()), clock(), rng()).unwrap();
    let t = p.root();
    // the same node before its write: what its other copy brings it
    let mut q = p.test_copy(clock()).unwrap();
    let ak = osis_base::Ak::new("x:v.0").unwrap();
    // a map past several pages, whose body goes as a tree of them
    let v = osis_base::Value::Map((0..4000).map(|i| (osis_base::Value::Int(i), osis_base::Value::Str(format!("{:0>60}", i * 7919)))).collect());
    let mut m = osis_engine::Mutation::new();
    m.set(t, &ak, &v).unwrap();
    let c = p.commit(m).unwrap().unwrap();
    let pk = p.package(&c).unwrap().unwrap();
    assert!(pk.blobs.len() > 1, "pages: {}", pk.blobs.len());

    let dev = Dev::new();
    let (mut st, mut follow) = (dev.open(), osis_sync::store::Follow::default());
    let e = &mut q;
    follow.settle(e, &mut st, Time(0)).unwrap();
    st.with_tx(|t| pk.blobs.iter().try_for_each(|(b, bytes)| t.put_blob(b, bytes.clone()))).unwrap();
    let got = e.ingest(&pk.bytes, Vec::new()).unwrap();
    assert_eq!(e.pending().len(), 1, "it waits for its pages: {got:?}");
    while follow.settle(e, &mut st, Time(0)).unwrap() {}
    assert!(e.pending().is_empty() && e.blob_wants().unwrap().missing.is_empty());
    assert_eq!(e.get(&t, &ak).unwrap(), Some(v));
}

/// Writer 1 is on no side; each other on the side of its number.
struct Forked;

impl osis_sync::store::Sides for Forked {
    fn stamp_key(&self, by: &osis_base::SignedBy) -> Option<osis_engine::sync::StampKey> {
        Some((by.actor, by.keys()[0]))
    }
    fn sides(&self, _t: &Tid, of: &[osis_engine::sync::StampKey]) -> Vec<Option<osis_engine::sync::KeySide>> {
        of.iter().map(|x| x.0.as_bytes()[0]).map(|n| (n > 1).then(|| osis_engine::sync::KeySide { received: n.into(), by: osis_base::SuccessionId([n; 32]) })).collect()
    }
}

/// The keys of writers 2 and 3 are of one side, each other's of its own.
struct TwoOfOne;

impl osis_sync::store::Sides for TwoOfOne {
    fn stamp_key(&self, by: &osis_base::SignedBy) -> Option<osis_engine::sync::StampKey> {
        Forked.stamp_key(by)
    }
    fn sides(&self, t: &Tid, of: &[osis_engine::sync::StampKey]) -> Vec<Option<osis_engine::sync::KeySide>> {
        let first = Forked.sides(t, &[(osis_base::ActorId::from_bytes([2; 32]), of[0].1)])[0];
        Forked.sides(t, of).into_iter().zip(of).map(|(x, k)| if k.0.as_bytes()[0] == 3 { first } else { x }).collect()
    }
}

// spec/sync-store.md §5 Sides: of what a side wrote by several keys the oldest goes first, whoever of it wrote that
#[test]
fn the_oldest_of_a_side_goes_whichever_key_stamped_it() {
    for order in [[2, 3], [3, 2]] {
        let (_dev, s, mut st) = one_kept();
        st.set_caps(&caps(&[("entries", 2)]));
        let mut took = Vec::new();
        for (n, by) in order.into_iter().chain([4]).enumerate() {
            let (b, x) = blob(100 + n, Class::Durable, None);
            let e = Entry { stamp: Some(Stamp::sign(&writer(by), &s.name(), &b, &wrap(1), &mut SeededRng::from_u64(0)).unwrap()), ..entry(&s, b, false) };
            assert_eq!(st.take(&s, &e, x, &TwoOfOne).unwrap(), Code::OK);
            took.push(b);
        }
        assert_eq!(took.iter().map(|b| st.entry(&s, b).unwrap().is_some()).collect::<Vec<_>>(), [false, true, true], "{order:?}");
    }
}

// spec/sync-store.md §5 Sides: what counts to no side goes for no side and has sides go for it; of the sides each keeps its share, tombstones
// counted; at the total the sides of the unit using most go first; a unit full for what is on no side is so no longer once a side came.
// Across a restart, durably as in memory.
#[test]
fn the_sides_of_a_fork_give_way() {
    for class in [Class::Durable, Class::Ephemeral] {
        let (dev, s, mut st) = one_kept();
        let exp = (class == Class::Ephemeral).then_some(10 * MAX_DRIFT_MS);
        let (mut n, at) = (1000, std::cell::Cell::new(0));
        let mut take = |st: &mut Store, by: u8, says: &dyn osis_sync::store::Sides| {
            n += 1;
            at.set(at.get() + 1);
            st.settle_at(Time(at.get())).unwrap();
            let prefix = Prefix::new([1; 16], exp.map(Time)).unwrap().with_class(class);
            let x = osis_blob::frame(&prefix, &[0; 1000], &mut SeededRng::from_u64(n)).unwrap().1;
            let b = osis_blob::blob_id(&x);
            let e = Entry { blob: b, wrap: wrap(1), stamp: Some(Stamp::sign(&writer(by), &s.name(), &b, &wrap(1), &mut SeededRng::from_u64(0)).unwrap()), own: false, class, expires: exp.map(Time) };
            (b, st.take(&s, &e, x, says).unwrap())
        };
        let part = |st: &Store| if class == Class::Durable { st.usage(&s).unwrap().0 } else { st.usage(&s).unwrap().1 };
        let held = |st: &Store, of: &[BlobId]| of.iter().filter(|b| st.entry(&s, b).unwrap().is_some()).count();
        let mut takes = |st: &mut Store, by: u8, n: usize| -> Vec<BlobId> { (0..n).map(|_| take(st, by, &Forked)).filter(|x| x.1 == Code::OK).map(|x| x.0).collect() };
        // room for twelve
        let shared = takes(&mut st, 1, 4);
        let one = part(&st).bytes / 4;
        let room = |k: u64| caps(&[(if class == Class::Durable { "bytes" } else { "memory_bytes" }, k * one + 1200)]);
        st.set_caps(&room(12));
        // its tombstones are a side's own: they leave the others the room they had
        for _ in 0..330 {
            for b in takes(&mut st, 3, 1) {
                assert_eq!(delete(&mut st, &s, &[del(&s, b, None)]), [Code::OK]);
            }
        }
        assert_eq!((takes(&mut st, 1, 4).iter().map(|b| delete(&mut st, &s, &[del(&s, *b, None)])).count(), held(&st, &shared)), (4, 4));
        // (they end)
        at.set(if class == Class::Durable { TOMBSTONE_LIFETIME_MS } else { MAX_DRIFT_MS } + 10_000);
        st.settle_at(Time(at.get())).unwrap();
        while st.settle_at(Time(at.get())).unwrap() {}
        let second = takes(&mut st, 3, 20);
        assert_eq!((second.len(), held(&st, &shared)), (8, 4), "a side fills what is free, and pushes out nobody");
        let first = takes(&mut st, 2, 3);
        assert_eq!((first.len(), held(&st, &second), held(&st, &second[..3])), (3, 5, 0), "its oldest go for one below its share");
        for by in 4..30 {
            takes(&mut st, by, 2);
        }
        assert_eq!((held(&st, &first), held(&st, &shared)), (3, 4), "any number after it take nothing from the first");
        assert!(held(&st, &second) >= 2, "nor from the second what is its share");
        let more = takes(&mut st, 1, 6);
        assert_eq!((more.len(), held(&st, &shared)), (6, 4), "all go for what is on none");
        assert_eq!(held(&st, &first), 1, "its share of what is left");
        assert_eq!(takes(&mut st, 1, 6).len(), 2, "within the caps");
        assert_eq!((held(&st, &first), held(&st, &more)), (0, 6));
        if class == Class::Durable {
            drop(st);
            let mut st = dev.open();
            syncs(&mut st, &[(s, Holding::Kept)]);
            st.set_caps(&room(12));
            // the total
            st.set_caps(&caps(&[("total_bytes", 9 * one + 1200)]));
            assert!(st.settle_total(&Forked).unwrap());
            assert_eq!((held(&st, &first), held(&st, &shared), held(&st, &more)), (0, 1, 6), "whose they are is kept: the sides first, then the oldest");
        }
    }
    // full while nobody knew of the fork
    let (_dev, s, mut st) = one_kept();
    st.set_caps(&caps(&[("entries", 1)]));
    let (b, x) = blob(100, Class::Durable, None);
    let of = |b: BlobId, by: u8| Entry { stamp: Some(Stamp::sign(&writer(by), &s.name(), &b, &wrap(1), &mut SeededRng::from_u64(0)).unwrap()), ..entry(&s, b, false) };
    struct Unknown;
    impl osis_sync::store::Sides for Unknown {
        fn stamp_key(&self, by: &osis_base::SignedBy) -> Option<osis_engine::sync::StampKey> {
            Forked.stamp_key(by)
        }
    }
    assert_eq!(st.take(&s, &of(b, 2), x, &Unknown).unwrap(), Code::OK);
    let (c, y) = blob(101, Class::Durable, None);
    assert_eq!(st.take(&s, &of(c, 1), y, &Unknown).unwrap(), Code::STORAGE_CAP);
    assert!(st.room_grew(&Unknown).unwrap().is_empty());
    st.set_caps(&caps(&[("entries", 1)]));
    assert_eq!(st.room_grew(&Forked).unwrap(), vec![s], "a side gives way to it now");
}
