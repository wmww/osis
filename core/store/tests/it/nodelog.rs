//! The node log's layout is the store's own; spec/sync-streams.md §3
//! states its properties.

use crate::common::*;
use osis_base::format::TOMBSTONE_LIFETIME_MS;
use osis_base::{BlobId, Tid};
use osis_crypto::SeededRng;
use osis_store::{INCARNATIONS_KEPT, NodeEvent, Store, StoreConfig};

fn l(n: u8) -> osis_blob::Unit {
    osis_blob::Unit::Kept(Tid::from_bytes([n; 24]))
}

fn b(n: u32) -> BlobId {
    let mut id = [0; 32];
    id[..4].copy_from_slice(&n.to_be_bytes());
    BlobId(id)
}

fn add(s: &mut Store, rng: &mut SeededRng, n: u32) {
    commit(s, rng, |t| t.log_added(l(1), b(n)).unwrap());
}

/// Whom the cursors here are given for.
const OF: &[u8] = b"pair";

/// A cursor at the log's end.
fn at_end(s: &mut Store, rng: &mut SeededRng) -> Vec<u8> {
    let mut t = s.transaction(rng).unwrap();
    let end = t.log_end().unwrap();
    t.log_cursor(end, 0, OF).unwrap().unwrap()
}

fn position(s: &mut Store, rng: &mut SeededRng, c: &[u8]) -> Option<u64> {
    s.transaction(rng).unwrap().log_position(c, OF).unwrap().map(|x| x.0)
}

fn events(s: &mut Store, rng: &mut SeededRng) -> Vec<NodeEvent> {
    s.transaction(rng).unwrap().log_read(0, usize::MAX - 1).unwrap().events.into_iter().map(|e| e.event).collect()
}

#[test]
fn read_pages_in_order_and_resumes_from_its_cursor() {
    let (_d, mut rng, mut s) = fresh(cfg());
    for n in 1..=5 {
        add(&mut s, &mut rng, n);
    }
    let mut t = s.transaction(&mut rng).unwrap();
    let r = t.log_read(0, 2).unwrap();
    assert!(r.more);
    assert_eq!(r.events.iter().map(|e| e.pos).collect::<Vec<_>>(), [1, 2]);
    let r = t.log_read(r.pos, 2).unwrap();
    assert!(r.more);
    assert_eq!(r.events.iter().map(|e| e.pos).collect::<Vec<_>>(), [3, 4]);
    let r = t.log_read(r.pos, 2).unwrap();
    assert!(!r.more);
    assert_eq!(r.events.iter().map(|e| e.pos).collect::<Vec<_>>(), [5]);
    let again = t.log_read(r.pos, 2).unwrap();
    assert!(!again.more && again.events.is_empty(), "a cursor at the end has nothing after it");
}

// the first append after a start records the incarnation before it, so a restart honours earlier cursors
#[test]
fn restart_with_appends_honours_earlier_cursors() {
    let (d, mut rng, mut s) = fresh(cfg());
    add(&mut s, &mut rng, 1);
    let c1 = at_end(&mut s, &mut rng);
    add(&mut s, &mut rng, 2);
    let c2 = at_end(&mut s, &mut rng);
    drop(s);
    let mut s = reopen(&d);
    add(&mut s, &mut rng, 3);
    assert_eq!(position(&mut s, &mut rng, &c1), Some(1));
    assert_eq!(position(&mut s, &mut rng, &c2), Some(2));
    let c3 = at_end(&mut s, &mut rng);
    assert_eq!(c3.len(), osis_store::CURSOR_LEN);
    drop(s);
    let mut s = reopen(&d);
    add(&mut s, &mut rng, 4);
    assert_eq!(position(&mut s, &mut rng, &c2), Some(2), "two restarts later");
}

// spec/sync-streams.md §3 (Cursor): one given for a pair names nothing for another
#[test]
fn a_cursor_names_a_position_for_its_pair_alone() {
    let (_d, mut rng, mut s) = fresh(cfg());
    add(&mut s, &mut rng, 1);
    let c = at_end(&mut s, &mut rng);
    let mut t = s.transaction(&mut rng).unwrap();
    assert_eq!((t.log_position(&c, OF).unwrap(), t.log_position(&c, b"another").unwrap()), (Some((1, 1)), None));
}

// a start that appends nothing costs nothing, and the cursor it issues names the incarnation still current
#[test]
fn restart_without_appends_writes_nothing() {
    let (d, mut rng, mut s) = fresh(cfg());
    add(&mut s, &mut rng, 1);
    let c = at_end(&mut s, &mut rng);
    drop(s);
    let before = d.backend.dump();
    let mut s = reopen(&d);
    let c2 = at_end(&mut s, &mut rng);
    assert_eq!(position(&mut s, &mut rng, &c), Some(1));
    let mut t = s.transaction(&mut rng).unwrap();
    t.log_read(1, 10).unwrap();
    let end = t.log_end().unwrap();
    t.log_cursor(end, 0, OF).unwrap().unwrap();
    t.log_position(&c, OF).unwrap().unwrap();
    t.commit().unwrap();
    drop(s);
    assert_eq!(d.backend.dump(), before, "a start and a read draw no incarnation");
    let mut s = reopen(&d);
    add(&mut s, &mut rng, 2);
    assert_eq!(position(&mut s, &mut rng, &c2), Some(1), "a cursor issued by an appendless start names the incarnation that ended at 1");
}

// a cursor is honoured only on this store's own history. The restored store's positions pass its lost
// sibling's: only the ended incarnation's recorded end tells the lost cursor from one it holds.
#[test]
fn restored_store_refuses_cursors_from_the_lost_history() {
    let (d, mut rng, mut s) = fresh(cfg());
    for n in 1..=3 {
        add(&mut s, &mut rng, n);
    }
    let held = at_end(&mut s, &mut rng);
    let backup = d.copy();
    for n in 4..=9 {
        add(&mut s, &mut rng, n);
    }
    let lost = at_end(&mut s, &mut rng);
    drop(s);
    let mut r = reopen(&backup);
    assert_eq!(position(&mut r, &mut rng, &lost), None, "past the restored end");
    for n in 10..=20 {
        add(&mut r, &mut rng, n);
    }
    assert_eq!(position(&mut r, &mut rng, &held), Some(3), "a cursor the restored history holds names what it covers");
    assert_eq!(position(&mut r, &mut rng, &lost), None, "position 9 of the lost history is not this store's 9");
}

// one that reaches past what this history holds is of another, however low its position
#[test]
fn a_restored_store_refuses_a_cursor_that_reaches_into_the_lost_history() {
    let (d, mut rng, mut s) = fresh(cfg());
    add(&mut s, &mut rng, 1);
    let backup = d.copy();
    for n in 2..=5 {
        add(&mut s, &mut rng, n);
    }
    let page = s.transaction(&mut rng).unwrap().log_cursor(1, 5, OF).unwrap().unwrap();
    assert_eq!(position(&mut s, &mut rng, &page), Some(1));
    let mut r = reopen(&backup);
    for n in 6..=12 {
        add(&mut r, &mut rng, n);
    }
    assert_eq!(position(&mut r, &mut rng, &page), None);
}

// a copy running beside the original
#[test]
fn live_copy_cursors_are_no_cursor_at_the_other() {
    let (d, mut rng, mut orig) = fresh(cfg());
    for n in 1..=3 {
        add(&mut orig, &mut rng, n);
    }
    let shared = at_end(&mut orig, &mut rng);
    let mut copy = reopen(&d.copy());
    for n in 4..=8 {
        add(&mut orig, &mut rng, n);
    }
    let of_orig = at_end(&mut orig, &mut rng);
    for n in 100..=110 {
        add(&mut copy, &mut rng, n);
    }
    let of_copy = at_end(&mut copy, &mut rng);
    for n in 9..=30 {
        add(&mut orig, &mut rng, n);
    }
    assert_eq!(position(&mut orig, &mut rng, &of_copy), None, "the copy's incarnation is unknown to the original");
    assert_eq!(position(&mut copy, &mut rng, &of_orig), None, "the original's cursor is past the end the copy recorded for it");
    assert_eq!(position(&mut orig, &mut rng, &shared), Some(3));
    assert_eq!(position(&mut copy, &mut rng, &shared), Some(3), "a position of the shared history names the same events on both");
}

#[test]
fn garbage_and_foreign_cursors_are_no_cursor() {
    let (_d, mut rng, mut s) = fresh(cfg());
    add(&mut s, &mut rng, 1);
    let mut c = at_end(&mut s, &mut rng);
    // another store: its own generator, so its own key
    let (d2, mut rng2) = (MemDevice::new(), SeededRng::from_u64(1));
    let mut other = Store::create(d2.backend(), d2.root(), cfg(), &mut rng2).unwrap();
    add(&mut other, &mut rng2, 1);
    let foreign = at_end(&mut other, &mut rng2);
    assert_eq!(position(&mut s, &mut rng, &foreign), None, "another store's key");
    assert_eq!(position(&mut s, &mut rng, b""), None);
    assert_eq!(position(&mut s, &mut rng, &c[..10]), None);
    c[30] ^= 1;
    assert_eq!(position(&mut s, &mut rng, &c), None, "a cursor is authenticated");
}

#[test]
fn incarnation_list_is_capped_oldest_first() {
    let small = StoreConfig { incarnations_kept: 3, ..cfg() };
    let (d, mut rng, mut s) = fresh(small);
    add(&mut s, &mut rng, 0);
    let mut cursors = vec![at_end(&mut s, &mut rng)];
    for n in 1..=small.incarnations_kept as u32 + 1 {
        s = Store::open(d.backend(), d.root(), small).unwrap();
        add(&mut s, &mut rng, n);
        cursors.push(at_end(&mut s, &mut rng));
    }
    // the list holds the kept incarnations before the current: the oldest, and only it, fell out
    assert_eq!(position(&mut s, &mut rng, &cursors[0]), None, "evicted");
    assert_eq!(position(&mut s, &mut rng, &cursors[1]), Some(2), "the oldest kept");
    assert_eq!(position(&mut s, &mut rng, cursors.last().unwrap()), Some(small.incarnations_kept as u64 + 2));
    assert_eq!(StoreConfig::default().incarnations_kept, INCARNATIONS_KEPT);
}

// spec/sync-streams.md §3: one open of the store is one incarnation, whatever it lands: an early cursor is never
// pushed out by its own open's landings.
#[test]
fn an_open_draws_one_incarnation_over_its_landings() {
    let small = StoreConfig { incarnations_kept: 1, ..cfg() };
    let (_d, mut rng, mut s) = fresh(small);
    add(&mut s, &mut rng, 0);
    let first = at_end(&mut s, &mut rng);
    for n in 1..=3 {
        add(&mut s, &mut rng, n);
    }
    assert_eq!(position(&mut s, &mut rng, &first), Some(1));
}

#[test]
fn an_entry_keeps_one_event_and_a_listing_is_the_live_set() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let mut t = s.transaction(&mut rng).unwrap();
    for _ in 0..5 {
        t.log_added(l(1), b(1)).unwrap();
    }
    t.log_added(l(1), b(2)).unwrap();
    t.log_deleted(l(1), b(2), 50).unwrap();
    t.commit().unwrap();
    assert_eq!(events(&mut s, &mut rng), [NodeEvent::Added(l(1), b(1)), NodeEvent::Deleted { unit: l(1), blob: b(2), at: 50 }]);
}

// compaction drops an earlier event but a cursor before the drop still gets the later one
#[test]
fn compaction_never_hides_the_later_event_from_a_cursor() {
    let (_d, mut rng, mut s) = fresh(cfg());
    add(&mut s, &mut rng, 1);
    add(&mut s, &mut rng, 2);
    let c = at_end(&mut s, &mut rng);
    add(&mut s, &mut rng, 1);
    let at = position(&mut s, &mut rng, &c).unwrap();
    let r = s.transaction(&mut rng).unwrap().log_read(at, 10).unwrap();
    assert_eq!(r.events.iter().map(|e| e.event).collect::<Vec<_>>(), [NodeEvent::Added(l(1), b(1))]);
}

#[test]
fn deletion_events_last_the_tombstone_lifetime() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let mut t = s.transaction(&mut rng).unwrap();
    t.log_deleted(l(1), b(1), 100).unwrap();
    t.log_deleted(l(1), b(2), 200).unwrap();
    t.log_added(l(1), b(3)).unwrap();
    assert!(!t.log_sweep(100 + TOMBSTONE_LIFETIME_MS - 1).unwrap());
    assert_eq!(t.log_read(0, 10).unwrap().events.len(), 3);
    assert!(!t.log_sweep(100 + TOMBSTONE_LIFETIME_MS).unwrap());
    let left: Vec<_> = t.log_read(0, 10).unwrap().events.into_iter().map(|e| e.event).collect();
    assert_eq!(left, [NodeEvent::Deleted { unit: l(1), blob: b(2), at: 200 }, NodeEvent::Added(l(1), b(3))]);
    t.log_deleted(l(1), b(1), 300).unwrap();
    t.commit().unwrap();
    assert_eq!(events(&mut s, &mut rng).len(), 3, "the swept entry's slot went with its event, so a later deletion logs");
}

// the deletion horizon only rises: a later deletion stamped earlier (a clock stepped back) is
// swept first, and the earlier one's position does not lower it
#[test]
fn the_horizon_never_falls() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let mut t = s.transaction(&mut rng).unwrap();
    t.log_deleted(l(1), b(1), 200).unwrap();
    t.log_deleted(l(1), b(2), 100).unwrap();
    let end = t.log_end().unwrap();
    t.log_sweep(200 + TOMBSTONE_LIFETIME_MS).unwrap();
    assert!(t.log_read(0, 10).unwrap().events.is_empty());
    assert_eq!(t.log_horizon().unwrap(), end);
}

#[test]
fn a_readded_entry_is_not_swept_as_its_old_deletion() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let mut t = s.transaction(&mut rng).unwrap();
    t.log_deleted(l(1), b(1), 100).unwrap();
    t.log_added(l(1), b(1)).unwrap();
    t.log_sweep(u64::MAX / 2).unwrap();
    assert_eq!(t.log_read(0, 10).unwrap().events.iter().map(|e| e.event).collect::<Vec<_>>(), [NodeEvent::Added(l(1), b(1))]);
}

// bounded by what the node holds: a swept deletion leaves nothing behind (a stale slot would
// cost about 60 B per entry ever deleted)
#[test]
fn swept_entries_leave_no_rows() {
    let (d, mut rng, mut s) = fresh(cfg());
    add(&mut s, &mut rng, 0);
    let baseline = d.backend.held_bytes();
    let n = 400;
    let mut t = s.transaction(&mut rng).unwrap();
    for i in 1..=n {
        t.log_added(l(1), b(i)).unwrap();
        t.log_deleted(l(1), b(i), 1).unwrap();
    }
    while t.log_sweep(1 + TOMBSTONE_LIFETIME_MS).unwrap() {}
    t.commit().unwrap();
    let grown = d.backend.held_bytes().saturating_sub(baseline);
    assert!(grown < u64::from(n) * 20, "{grown} B left behind by {n} swept entries");
}

#[test]
fn forgetting_a_unit_logs_no_deletion_and_keeps_others() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let mut t = s.transaction(&mut rng).unwrap();
    for n in 0..600 {
        t.log_added(l(1), b(n)).unwrap();
    }
    t.log_deleted(l(1), b(999), 7).unwrap();
    t.log_added(l(2), b(1)).unwrap();
    t.log_forget(l(1)).unwrap();
    assert_eq!(t.log_read(0, 10_000).unwrap().events.iter().map(|e| e.event).collect::<Vec<_>>(), [NodeEvent::Added(l(2), b(1))]);
    assert!(!t.log_sweep(u64::MAX / 2).unwrap());
}

// spec/sync-streams.md §3: a unit's began event is logged once per incarnation of its log here:
// again only after `log_forget` ended the one before, at a later position.
#[test]
fn a_began_event_is_logged_once_per_incarnation() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let mut t = s.transaction(&mut rng).unwrap();
    assert!(t.log_began(l(1)).unwrap());
    assert!(!t.log_began(l(1)).unwrap(), "one stands");
    t.log_added(l(1), b(1)).unwrap();
    t.log_forget(l(1)).unwrap();
    assert!(t.log_read(0, 10_000).unwrap().events.is_empty(), "forgotten with the unit");
    assert!(t.log_began(l(1)).unwrap(), "a new incarnation");
    let e = t.log_read(0, 10_000).unwrap().events;
    assert_eq!(e.iter().map(|e| (e.event, e.pos)).collect::<Vec<_>>(), [(NodeEvent::Began(l(1)), 3)]);
}

// the held-set log (notes/sync-opens.md, Records): a sequence of its own, never given twice, moving only when a
// fingerprint differs, sharing nothing with the node log's positions
#[test]
fn the_held_set_log_has_its_own_sequence() {
    let (d, mut rng, mut s) = fresh(cfg());
    add(&mut s, &mut rng, 1);
    let mut t = s.transaction(&mut rng).unwrap();
    assert_eq!(t.held_note(b"one", &[1; 32]).unwrap(), 1);
    assert_eq!(t.held_note(b"one", &[1; 32]).unwrap(), 1, "an unchanged fingerprint moves nothing");
    assert_eq!(t.held_note(b"one", &[2; 32]).unwrap(), 2);
    assert_eq!(t.log_end().unwrap(), 1, "the node log does not move");
    t.held_forget(b"one").unwrap();
    t.commit().unwrap();
    drop(s);
    let mut s = reopen(&d);
    let mut t = s.transaction(&mut rng).unwrap();
    assert!(t.held_keys().unwrap().is_empty());
    assert_eq!(t.held_note(b"two", &[1; 32]).unwrap(), 3, "a position is never given twice");
}

fn filled(n: u32) -> MemDevice {
    let (d, mut rng, mut s) = fresh(StoreConfig::default());
    let mut t = s.transaction(&mut rng).unwrap();
    for i in 0..n {
        t.log_added(l(1), b(i)).unwrap();
    }
    t.commit().unwrap();
    drop(s);
    d
}

// a reader's cost is what comes after its cursor, whatever the log holds
#[test]
fn reading_from_a_cursor_costs_what_is_after_it() {
    let read_cost = |n: u32| {
        let d = filled(n);
        let mut s = Store::open(Box::new(d.backend.clone()), Box::new(d.root.clone()), StoreConfig::default()).unwrap();
        let before = d.backend.io();
        let mut rng = SeededRng::from_u64(0);
        let r = s.transaction(&mut rng).unwrap().log_read(u64::from(n) - 5, 100).unwrap();
        assert_eq!(r.events.len(), 5);
        (d.backend.io() - before).reads
    };
    let (small, large) = (read_cost(2_000), read_cost(20_000));
    assert!(large <= small + 8, "reads {small} at n, {large} at 10n");
}

// a whole log's listing is the live set; its write path is a few rows per event
#[test]
fn an_event_costs_a_few_rows() {
    let count = |n: u32| {
        let d = filled(n);
        d.backend.held_bytes()
    };
    let (a, b) = (count(2_000), count(12_000));
    let per = (b - a) / 10_000;
    assert!(per <= 250, "{per} stored bytes per event");
}

// a join reads one unit's events alone, from its own index: its cost and its events do not
// depend on what other units logged; the position it ends at resumes it
#[test]
fn a_join_reads_one_unit_alone() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let mut t = s.transaction(&mut rng).unwrap();
    for n in 0..40 {
        t.log_added(l(1 + (n % 4) as u8), b(n)).unwrap();
    }
    let r = t.log_read_sync(&l(2), 0, 5).unwrap();
    assert!(r.more && r.events.len() == 5);
    assert!(r.events.iter().all(|e| e.event.unit() == l(2)));
    let rest = t.log_read_sync(&l(2), r.pos, 100).unwrap();
    assert!(!rest.more);
    assert_eq!(rest.events.len(), 5, "ten entries in all");
    // a later event of an entry moves it in the index too
    t.log_added(l(2), b(1)).unwrap();
    let again = t.log_read_sync(&l(2), rest.pos, 100).unwrap();
    assert_eq!(again.events.iter().map(|e| e.event).collect::<Vec<_>>(), [NodeEvent::Added(l(2), b(1))]);
    assert_eq!(t.log_read_sync(&l(2), 0, 100).unwrap().events.len(), 10, "compacted: one event per subject");
}
