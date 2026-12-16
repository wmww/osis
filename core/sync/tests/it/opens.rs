//! Opens: records, statements, the shared set, filters, Offer and outdated opens (spec/sync-opens.md §3-§6),
//! between honest sides and against hostile scripted peers (harness::scripted). Each test named
//! for a NetOpen control (the NetOpen TLA model (removed; git history), `ON_*`) fails when that control's rule
//! is taken out of `osis_sync::opens`.

use crate::harness::scripted::*;
use osis_base::Tid;
use std::collections::BTreeSet;
use osis_blob::{Unit, UnitKind};
use osis_proto::{Code, Msg, OfferItem};
use osis_sync::opens::{Leaving, Moved, Peer};
use osis_sync::session::Proven;
use osis_sync::types::{Credential, SourceClass};

const S: Unit = Unit { tid: Tid::from_bytes([5; 15]), kind: UnitKind::Thing };
/// S's thing's kept unit: what a side keeping it in a blind store holds, and a reader serving it.
const K: Unit = Unit { tid: Tid::from_bytes([5; 15]), kind: UnitKind::Kept };

/// Two readers of S at one step, met (`reader_pair`).
fn readers() -> Pair {
    let mut p = reader_pair(account(1), account(2));
    p.run();
    p
}

/// Two readers of S at one step, settled, `a` dialing `b` proving `pa` and `pb`; nothing routed
/// yet.
fn reader_pair(pa: Proven, pb: Proven) -> Pair {
    let st = StepKeys::new(1, 0);
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    a.set(S, Some(reader(&st, &[])));
    b.set(S, Some(reader(&st, &[])));
    Pair::new(a, b, pa, pb)
}

// spec/sync-opens.md §5 (opening): one Hit and its answer open S both ways.
#[test]
fn one_hit_opens_both_ways() {
    let p = readers();
    assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S));
    let m = &p.a.opens.members(p.ca)[&S];
    assert_eq!((m.class, m.by), (SourceClass::Reader, Some(Credential::ReadProof(StepKeys::new(1, 0).read))), "opened at read by the read proof, tested first");
    assert!(p.a.opens.record(p.ca).is_some() && p.b.opens.record(p.cb).is_some());
}

// spec/sync-opens.md §3 (pair key): a second connection resumes the record: its members open
// again without an Offer, the digests match.
#[test]
fn a_record_resumes_its_shared_set() {
    let mut p = readers();
    p.close();
    p.a.moved.clear();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S));
    assert!(p.a.moved.iter().any(|m| matches!(m, Moved::Taken(c, ..) if *c == p.ca)), "the record taken: its members open on it");
    assert!(p.a.opens.agreed(p.ca) && p.b.opens.agreed(p.cb));
}

// spec/sync-set.md §3 (To be waited for: a source, or a record N keeps holding S as a member), spec/keys.md §15 (Lost access: no peer but its account's nodes): S is
// waited on while the connection has it open and, once closed, while the kept record holds it;
// a peer whose proven things the caller skips (this account's own nodes, for a self-removal)
// holds no wait.
#[test]
fn waited_by_a_connection_or_a_kept_record() {
    let mut p = readers();
    let other = |a: &osis_store::Named| if a.things().contains(&tid(2)) { Peer::Skipped } else { Peer::Unlisted };
    let wait = |p: &Pair, s: &Unit, f: &dyn Fn(&osis_store::Named) -> Peer| p.a.opens.wait_for(&p.a.store, s, |_, n| f(n)).unwrap();
    assert!(wait(&p, &S, &|_| Peer::Unlisted), "open on a connection");
    assert!(!wait(&p, &S, &other), "only a skipped peer");
    assert!(!wait(&p, &sid(9), &|_| Peer::Unlisted), "held by nobody");
    p.close();
    assert!(wait(&p, &S, &|_| Peer::Unlisted), "the peer away: its record holds S");
    assert!(!wait(&p, &S, &other), "its record names a skipped thing");
}

// spec/sync-set.md §3 (To be waited for: one the rosters name while no record of it acknowledged
// S's current credentials), spec/sync-opens.md §5 Testing (`acked_pos`): S joins `a` while
// `b` is away, so no record holds it: `a` waits for `b` when the rosters say `b` may hold S, and
// not for a peer they do not name, nor once `b`'s record acknowledges S with S not a member, nor
// past a restart of what it read; records naming the same things are one peer; the wait comes
// back when S's credentials move again, and once `b` holds S too it is its member.
#[test]
fn a_unit_just_joined_waits_for_a_peer_the_rosters_name() {
    let s2 = sid(7);
    let mut p = readers();
    p.close();
    let may = |_: &osis_store::Named| Peer::MayHold;
    let wait = |p: &Pair, f: &dyn Fn(&osis_store::Named) -> Peer| p.a.opens.wait_for(&p.a.store, &sid(7), |_, n| f(n)).unwrap();
    let st = StepKeys::new(2, 0);
    p.a.set(s2, Some(reader(&st, &[])));
    assert!(wait(&p, &may), "b away, its record not told of S");
    assert!(!wait(&p, &|_| Peer::Unlisted), "a peer the rosters do not name");
    assert!(!wait(&p, &|_| Peer::Skipped));
    p.a.restart();
    assert!(wait(&p, &may), "a restart reads the same from the record's rows");
    p.connect(2, account(1), account(2));
    p.run();
    assert!(!p.a.open(p.ca, &s2));
    assert!(!wait(&p, &may), "b acknowledged S, not a member: it does not hold S");
    p.close();
    p.a.restart();
    assert!(!wait(&p, &may), "nor after a restart");
    // a second record naming the same things (a crash's leftover until the pair's next take, §3 One
    // record per pair) is the same peer: told by one of its records, it is told; one naming other things is another peer
    p.a.store.with_tx(|t| t.record_create([9; 32], &named(2)).map(drop)).unwrap();
    p.a.restart();
    assert!(!wait(&p, &may), "the same peer, told by its other record");
    p.a.store.with_tx(|t| t.record_create([8; 32], &named(3)).map(drop)).unwrap();
    p.a.restart();
    assert!(wait(&p, &may) && !wait(&p, &|a| if a.things().contains(&tid(3)) { Peer::Unlisted } else { Peer::MayHold }), "another peer, never told");
    let st3 = StepKeys::new(3, 0);
    p.a.set(s2, Some(reader(&st3, &[])));
    assert!(wait(&p, &may), "S's credentials moved: b not told of them");
    p.b.set(s2, Some(reader(&st3, &[])));
    p.connect(3, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &s2) && wait(&p, &|_| Peer::Unlisted), "open: a member");
}

// spec/sync-set.md §3 (To be waited for: not one whose records went),
// spec/sync-opens.md §3 (RECORD_BUDGET): the record of a peer away that was never told of S goes
// past the budget, and the wait with it: nothing stays stuck on a peer that never returns.
#[test]
fn an_evicted_record_ends_its_wait() {
    let s2 = sid(7);
    let mut p = readers();
    p.close();
    let st = StepKeys::new(2, 0);
    p.a.set(s2, Some(reader(&st, &[])));
    let wait = |p: &Pair| p.a.opens.wait_for(&p.a.store, &s2, |_, _| Peer::MayHold).unwrap();
    assert!(wait(&p) && wait_s(&p), "b's record: not told of s2, holding S");
    p.a.opens.set_record_budget(0);
    assert_eq!(p.a.flush().len(), 1);
    assert!(!wait(&p) && !wait_s(&p), "the record gone, nothing to wait for");
}

fn wait_s(p: &Pair) -> bool {
    p.a.opens.wait_for(&p.a.store, &S, |_, _| Peer::Unlisted).unwrap()
}

fn sid(n: u8) -> Unit {
    Unit::thing(Tid::from_bytes([n; 15]))
}

/// The Hits of every Offer among `sent`.
fn offered_hits(sent: &[(osis_sync::types::ConnId, Msg)]) -> usize {
    of_kind(sent, 37).iter().map(|m| match m {
        Msg::Offer { items, .. } => items.iter().filter(|i| matches!(i, OfferItem::Hit { .. })).count(),
        _ => 0,
    }).sum()
}

// spec/sync-opens.md §4 (source): a reader opens a node keeping S in a blind store by a credential of its
// step; the member is a store source at that step. Neither knows the other: no record (§3).
#[test]
fn a_reader_opens_a_store_at_its_step() {
    let st = StepKeys::new(1, 0);
    let mut r = Side::new(1);
    let mut k = Side::new(2);
    r.table.set(K, Some(reader(&st, &[])));
    k.table.set(K, Some(store(&st)));
    let mut p = Pair::new(r, k, Proven::default(), Proven::default());
    p.run();
    assert!(p.a.opens.record(p.ca).is_none() && p.b.opens.record(p.cb).is_none());
    assert!(p.a.open(p.ca, &K) && p.b.open(p.cb, &K));
    assert_eq!(p.a.opens.members(p.ca)[&K].class, SourceClass::Store);
}

// spec/sync-opens.md §3 (The peer's statements: of the units a side syncs no more its record
// keeps only asks) and §4 (Held-set log: a side that stops naming a unit while no connection
// holds the record lists that open again): a node stops syncing K (its store shredded, as the
// product's leave does it) in a step lost at any point after. Its record still holds K's member
// (the shred leaves that row to opens) and the peer's statement of K,
// so the next start judges K left: the open lists again at the next take and the peer drops
// this node as a source of K. `lost`: the whole of opens' step (it never ran), or only its
// end (the held-set log's entry went, the record's write did not).
fn a_unit_left_in_a_lost_step_is_stated_gone(reader_leaves: bool, lost: fn(&mut Side)) {
    let st = StepKeys::new(1, 0);
    let mut r = Side::new(1);
    let mut k = Side::new(2);
    for x in [&mut r, &mut k] {
        x.table.set(S, Some(reader(&st, &[])));
    }
    r.table.set(K, Some(reader(&st, &[])));
    k.table.set(K, Some(store(&st)));
    let mut p = Pair::new(r, k, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &K) && p.b.open(p.cb, &K) && p.a.open(p.ca, &S), "K shared, the reader's source a store");
    p.close();
    let left = if reader_leaves { &mut p.a } else { &mut p.b };
    left.table.set(K, None);
    lost(left);
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S), "S stays shared");
    assert!(!p.a.open(p.ca, &K) && !p.b.open(p.cb, &K), "K is synced by one side alone: shared by neither");
}

#[test]
fn a_unit_a_store_left_unseen_is_stated_gone() {
    a_unit_left_in_a_lost_step_is_stated_gone(false, Side::restart);
}

// The reader's record holds the store's statement of K as an ask, kept of units it does not
// sync: K's member row alone shows the statement gone is owed.
#[test]
fn a_unit_a_reader_left_unseen_is_stated_gone() {
    a_unit_left_in_a_lost_step_is_stated_gone(true, Side::restart);
}

#[test]
fn a_unit_a_store_left_in_a_step_cut_short_is_stated_gone() {
    a_unit_left_in_a_lost_step_is_stated_gone(false, Side::crash_settling);
}

#[test]
fn a_unit_a_reader_left_in_a_step_cut_short_is_stated_gone() {
    a_unit_left_in_a_lost_step_is_stated_gone(true, Side::crash_settling);
}

// spec/sync-opens.md §6 (Judging: a unit leaving the sync set is judged so in every record;
// Incarnations, Of S's log at the source): S shredded while it stays synced, in a step lost
// before its end, left no sync set, so the record owes its peer nothing: S's member row and the
// peer's statement of it stand (the store's shred leaves both to opens), and both sides still
// share S at the next take. That S's log here began again is the stream's to tell (its began
// event), and this side's own positions went with the shred.
#[test]
fn s_shredded_while_synced_in_a_step_cut_short_stays_shared() {
    let mut p = readers();
    let rid = osis_sync::store::Source::Record(p.a.opens.record(p.ca).unwrap());
    p.close();
    p.a.settle();
    p.a.store.shred(&S).unwrap();
    p.a.crash_settling();
    assert!(p.a.opens.member_at(rid, &S).is_some(), "a member of the record still");
    let from = p.log.len();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S), "shared at both");
    assert_eq!(units_named(&p.log[from..]), 0, "nothing was owed");
}

// spec/sync-opens.md §4 (Admissible: keeping S in a blind store with no head, its step is the newest sync
// secret it holds) and spec/sync-store.md §6 (Walk): a node granted sync that starts keeping S
// after the reader tested it there (nothing shown then) opens S by its own test when it does;
// the reader tests S again once, for the store's filter showing a credential of S
// (spec/sync-opens.md §5 Testing), and nothing else. A store with no step showing and testing
// nothing fails this.
#[test]
fn a_store_granted_later_opens_with_no_head() {
    let st = StepKeys::new(1, 0);
    let mut r = Side::new(1);
    let k = Side::new(2);
    r.set(K, Some(reader(&st, &[])));
    let mut p = Pair::new(r, k, account(1), account(2));
    p.run();
    assert!(!p.a.open(p.ca, &K));
    let tested = p.a.opens.work().tested;
    p.b.set(K, Some(store_no_head(&[&st])));
    p.run();
    assert!(p.a.open(p.ca, &K) && p.b.open(p.cb, &K), "open both ways");
    assert_eq!(p.a.opens.members(p.ca)[&K].class, SourceClass::Store);
    assert!(p.a.opens.work().tested <= tested + 1, "the reader tested S again once at most");
}

// spec/sync-opens.md §4 (Source: a class that moves is a change of its naming, stated as any):
// a, sharing S with b, comes to hold S as a stub and back to read before b reads its first
// statement; at the end each side holds one member at a's class now. Control: a staying a stub.
#[test]
fn a_class_moving_and_back_settles_on_one_member() {
    use osis_sync::types::Holding;
    for back in [true, false] {
        let st = StepKeys::new(1, 0);
        let creds = |h: Holding| osis_sync::opens::holds::Creds { holding: Some(h), ..reader(&st, &[]) };
        let mut a = Side::new(1);
        let mut b = Side::new(2);
        a.table.set(S, Some(creds(Holding::Read)));
        b.table.set(S, Some(creds(Holding::Read)));
        let mut p = Pair::new(a, b, account(1), account(2));
        p.run();
        assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S));
        // a's statements and its Offer declaring keys go out; a reads again before b takes them
        p.a.set(S, Some(creds(Holding::Stub)));
        if back {
            p.a.set(S, Some(creds(Holding::Read)));
        }
        p.run();
        let class = if back { SourceClass::Reader } else { SourceClass::Stub };
        assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S), "open again");
        assert_eq!(p.b.opens.members(p.cb)[&S].class, class, "b holds a's class as a declares it now");
        assert_eq!(p.a.opens.members(p.ca)[&S].own, class);
    }
}

// spec/sync-opens.md §4 (shared set): a side keeping no shared set yet answers its requests 14.
#[test]
fn no_shared_set_yet_answers_14() {
    let mut r = Side::new(1);
    let mut adv = Adv::connect(&mut r, false, [1; 32], [2; 32], Proven::default());
    let id = adv.id();
    adv.send(&mut r, Msg::Beacons { id, generation: 1, base: None, f: 8, lo: 0, hi: 256, gcs: Vec::new(), more: false });
    assert!(r.sent().iter().any(|(_, m)| *m == Msg::Error { id, code: Code::DECLINED }));
}

// spec/sync-opens.md §5 (Filter): every shown credential's beacon goes to every connection, one
// whose peer proved nothing included: a reader's sync proof and read proof.
#[test]
fn every_beacon_goes_to_every_peer() {
    let st = StepKeys::new(1, 0);
    let mut r = Side::new(1);
    r.set(S, Some(reader(&st, &[])));
    let (_adv, sent) = Adv::dials(&mut r, Proven::default(), [2; 32]);
    assert_eq!(filter_values(&sent).0.len(), 2, "the sync proof and the read proof");
}

// spec/sync-opens.md §4 (What a request is answered), spec/sync-deposits.md §1 (Who takes it): a
// Deposit item for S not open on the connection is answered 14, as for a unit not synced,
// whatever the store would answer it (here: taken, or refused for now while S has no head).
#[test]
fn a_deposit_for_s_not_open_is_answered_as_unknown() {
    for store in [Code::OK, Code::RATE_LIMITED] {
        let mut r = Side::new(1);
        r.table.set(K, Some(store_no_head(&[&StepKeys::new(1, 0)])));
        r.table.deposited = store;
        r.settle();
        let (mut adv, _) = Adv::dials(&mut r, Proven::default(), [2; 32]);
        let d = osis_proto::DepositItem { unit: K.name(), blob: vec![0x53; 120], wrap: [5; 57], sig: osis_crypto::Signature([7; 64]) };
        assert_eq!(adv.offer(&mut r, vec![OfferItem::Deposit(d)])[0].code, Code::DECLINED, "store answering {store:?}");
    }
}

// spec/sync-opens.md §5 (filter): additions naming a base the receiver does not hold are
// answered 13; a page breaking the format is answered 2 and closes the connection.
#[test]
fn a_filter_on_an_unheld_base_is_answered_13() {
    let mut r = Side::new(1);
    let (mut adv, _) = Adv::dials(&mut r, Proven::default(), [2; 32]);
    let id = adv.id();
    adv.send(&mut r, Msg::Beacons { id, generation: 2, base: Some(1), f: 8, lo: 0, hi: 256, gcs: Vec::new(), more: false });
    assert_eq!(shared(&r.sent(), id).unwrap()[0].code, Code::UNKNOWN_UNIT);
    let id = adv.id();
    adv.send(&mut r, Msg::Beacons { id, generation: 3, base: None, f: 8, lo: 0, hi: 128, gcs: Vec::new(), more: false });
    assert!(r.sent().iter().any(|(_, m)| *m == Msg::Error { id, code: Code::MALFORMED }));
    assert!(!r.pipe.closed.is_empty());
}

// spec/sync-opens.md §3 (records): a connection with an acknowledged record sends additions
// first, not a whole filter.
#[test]
fn a_resumed_record_sends_additions_first() {
    let mut p = readers();
    p.close();
    p.log.clear();
    p.connect(2, account(1), account(2));
    p.run();
    let bases: Vec<Option<u64>> = p.log.iter().filter_map(|(from_a, m)| match m {
        Msg::Beacons { base, .. } if *from_a => Some(*base),
        _ => None,
    }).collect();
    assert!(!bases.is_empty() && bases.iter().all(Option::is_some), "{bases:?}");
}

/// Two readers sharing units 1 to 4 (room in the whole filter for later additions); `a`
/// comes to hold unit 5 and sends its additions, whose answer is lost with the connection
/// (`b` read them when `stored`), closed.
fn answer_lost(stored: bool) -> Pair {
    let st = StepKeys::new(1, 0);
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    for i in 1..=4 {
        for x in [&mut a, &mut b] {
            x.set(sid(i), Some(reader(&st, &[])));
        }
    }
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    p.a.set(sid(5), Some(reader(&st, &[])));
    let sent = p.a.sent();
    assert!(!of_kind(&sent, 36).is_empty(), "a sent additions");
    if stored {
        for (c, m) in sent {
            if c == p.ca {
                p.b.take(p.cb, incoming(m));
            }
        }
    }
    p.close();
    p
}

/// `answer_lost(stored)`, connected again: the bases of `a`'s generations on the new connection,
/// and the codes `b` answered them with.
fn after_a_lost_answer(stored: bool) -> (Vec<Option<u64>>, Vec<Code>) {
    let mut p = answer_lost(stored);
    p.log.clear();
    p.connect(2, account(1), account(2));
    p.run();
    let gens: Vec<(osis_proto::Id, Option<u64>)> = p.log.iter().filter_map(|(from_a, m)| match m {
        Msg::Beacons { id, base, .. } if *from_a => Some((*id, *base)),
        _ => None,
    }).collect();
    let codes = p.log.iter().filter_map(|(from_a, m)| match m {
        Msg::Shared { id, items, .. } if !from_a && gens.iter().any(|(g, _)| g == id) => items.first().map(|i| i.code),
        _ => None,
    }).collect();
    (gens.into_iter().map(|(_, b)| b).collect(), codes)
}

// spec/sync-opens.md §5 (filter: A generation never acknowledged; A receiver takes additions
// on their base or on a later generation): a
// generation whose answer was lost with its connection, read by the peer or not, is followed on
// the next connection by additions on the last acknowledged one, taken: no whole filter.
#[test]
fn a_lost_answer_costs_no_whole_filter() {
    for stored in [false, true] {
        let (bases, codes) = after_a_lost_answer(stored);
        assert!(!bases.is_empty() && bases.iter().all(Option::is_some), "read {stored}: additions only: {bases:?}");
        assert!(codes.iter().all(|c| *c == Code::OK), "read {stored}: taken: {codes:?}");
    }
}

// spec/sync-opens.md §5 (filter: A receiver takes additions on a later generation; a whole generation
// replaces additions once they pass its entries), spec/wire.md §11.2 (Beacons): after a lost
// answer the peer read, both sides count the additions alike: later additions up to the whole
// one's entries are taken, never closed as breaking the count, and past it a whole one follows.
#[test]
fn additions_after_a_lost_answer_keep_both_counts_alike() {
    let st = StepKeys::new(1, 0);
    let mut p = answer_lost(true);
    p.connect(2, account(1), account(2));
    p.run();
    p.log.clear();
    // counted apart, the additions of unit 8 fill `a`'s room but pass `b`'s on every
    // connection: never taken
    for i in 6..=12 {
        p.a.set(sid(i), Some(reader(&st, &[])));
        p.run();
        if i == 8 {
            p.close();
            p.connect(3, account(1), account(2));
            p.run();
        }
    }
    assert!(p.b.pipe.closed.is_empty(), "b closed: {:?}", p.b.pipe.closed);
    let errors: Vec<_> = p.log.iter().filter(|(from_a, m)| !from_a && matches!(m, Msg::Error { .. })).collect();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(p.log.iter().any(|(from_a, m)| *from_a && matches!(m, Msg::Beacons { base: None, .. })), "a whole one once the additions pass its entries");
}

/// A reader `r` of S at step (1, 0) that Adv dials proving account 9; r's additions acknowledged,
/// then Adv's filter shows `shown(step)` of S.
fn adv_reading(shown: fn(&StepKeys) -> Vec<[u8; 32]>) -> (StepKeys, Side, Adv) {
    let st = StepKeys::new(1, 0);
    let mut r = Side::new(1);
    r.set(S, Some(reader(&st, &[])));
    let (mut adv, sent) = Adv::dials(&mut r, account(9), [2; 32]);
    for m in of_kind(&sent, 36) {
        let id = m.id();
        adv.send(&mut r, Msg::Shared { id, items: vec![osis_proto::SharedItem::code(Code::OK)], at: None });
    }
    adv.filter(&mut r, &shown(&st), &S);
    (st, r, adv)
}

// spec/sync-opens.md §5 (Testing: at most one Offer unanswered; a Hit refused is tried again only
// once something re-marks P or moves `changed_at(P)`): Hits past what one Offer carries go in the
// Offers that follow, each once. A test cut at a full Offer and made again from the same position
// sent the Hits a peer refused again at each answer, for good, and those past them never.
#[test]
fn hits_past_one_offer_go_once_each() {
    let head = StepKeys::new(1, 0);
    let older: Vec<StepKeys> = (1..=3u8).flat_map(|seed| (1..=180u8).map(move |n| StepKeys::new(seed, n))).collect();
    let mut r = Side::new(1);
    r.set(S, Some(reader(&head, &older)));
    let (mut adv, sent) = Adv::dials(&mut r, account(9), [2; 32]);
    for m in of_kind(&sent, 36) {
        adv.send(&mut r, Msg::Shared { id: m.id(), items: vec![osis_proto::SharedItem::code(Code::OK)], at: None });
    }
    let shown: Vec<[u8; 32]> = std::iter::once(&head).chain(&older).flat_map(|st| [st.read, st.proof]).collect();
    adv.filter(&mut r, &shown, &S);
    let mut offers = Vec::new();
    for _ in 0..4 {
        r.settle();
        let Some(Msg::Offer { id, items }) = of_kind(&r.sent(), 37).pop() else { break };
        offers.push(items.len());
        adv.send(&mut r, Msg::Shared { id, items: vec![osis_proto::SharedItem::code(Code::DECLINED); items.len()], at: None });
    }
    let cap = osis_proto::limits::MAX_OFFER_ITEMS;
    assert_eq!(offers, vec![cap, shown.len() - cap], "each Hit once");
}

/// `adv_reading` showing S's sync proof: r Hits once, Adv refuses.
fn refused_hit() -> (StepKeys, Side, Adv) {
    let (st, mut r, mut adv) = adv_reading(|st| vec![st.proof]);
    let sent = r.sent();
    assert_eq!(offered_hits(&sent), 1);
    let oid = of_kind(&sent, 37)[0].id();
    adv.send(&mut r, Msg::Shared { id: oid, items: vec![osis_proto::SharedItem::code(Code::DECLINED)], at: None });
    r.sent();
    (st, r, adv)
}

// spec/sync-opens.md §5 (testing): a Hit that opened nothing is tried again on that connection
// only once something re-marks S or moves `changed_at(S)` (here a credential of S moving).
#[test]
fn a_refused_hit_is_tried_again_only_when_remarked() {
    let (st, mut r, mut adv) = refused_hit();
    // A later filter arrival tests nothing new.
    let id = adv.id();
    adv.send(&mut r, Msg::Beacons { id, generation: 2, base: Some(1), f: 8, lo: 0, hi: 256, gcs: Vec::new(), more: false });
    assert_eq!(offered_hits(&r.sent()), 0, "not tried again without a re-mark");
    // `changed_at(S)` moving tries it again
    r.set(S, Some(reader(&StepKeys::new(1, 1), std::slice::from_ref(&st))));
    assert_eq!(offered_hits(&r.sent()), 1, "tried again once changed_at(S) moved");
}

// spec/sync-opens.md §5 (Testing: at a filter arrival, the sharing points whose tested
// credentials' beacons its new entries may show): an addition whose value an entry held already
// has (a Hit on it refused, a false positive then) is a new entry all the same: a claim written
// at the peer since may be what it shows, so S is tested again (fails with only values the held
// filter lacks counting as new).
#[test]
fn an_addition_at_a_value_held_tests_again() {
    let (st, mut r, mut adv) = refused_hit();
    // additions holding that value again
    let (f, b) = (osis_proto::filter::filter_width(1), osis_crypto::kdf::beacon(&st.proof, S.tid.as_bytes(), &adv.r()));
    let gcs = osis_proto::filter::encode_gcs(&[osis_proto::filter::beacon_value(&b, f)], 0);
    let id = adv.id();
    adv.send(&mut r, Msg::Beacons { id, generation: 2, base: Some(1), f, lo: 0, hi: 1 << f, gcs, more: false });
    assert_eq!(offered_hits(&r.sent()), 1, "tested again on the addition");
}

// spec/sync-opens.md §5 (Testing): every tested credential of S the peer's filter shows is
// offered, strongest first: an entry may be a false positive the peer refuses, and the next may
// still open S. r reads S; Adv's filter shows its read and sync proofs, Adv refuses the read
// proof's Hit and accepts the sync proof's: r opens S by it (fails with one Hit per sharing
// point).
#[test]
fn a_hit_refused_beside_another_of_its_point_leaves_the_other_to_open_it() {
    let (st, mut r, mut adv) = adv_reading(|st| vec![st.read, st.proof]);
    let sent = r.sent();
    assert_eq!(offered_hits(&sent), 2, "each shown credential offered");
    let oid = of_kind(&sent, 37)[0].id();
    let ok = osis_proto::SharedItem { code: Code::OK, tag: Some(adv.tag_on(&st.proof, &S)), sig: None, level: osis_proto::Level::Sync };
    adv.send(&mut r, Msg::Shared { id: oid, items: vec![osis_proto::SharedItem::code(Code::DECLINED), ok], at: None });
    // opened, r finds its units there
    assert!(r.sent().iter().any(|(_, m)| matches!(m, Msg::Units { tid, .. } if *tid == S.tid)), "S open by the sync proof");
}



// spec/sync-opens.md §4 (Admissible: a reader shows the sync proof of each sync epoch whose secret
// it holds): r reads S at head 1, holding head 0's sync secret too; Adv's Hit on head 0's proof
// opens S (outdated here), so a peer holding only that older proof is served what supersedes its
// epoch, its removal among it (fails with only the head's sync proofs shown: the Hit is refused and
// such a peer never hears its removal).
#[test]
fn a_reader_shows_every_held_sync_proof() {
    use osis_crypto::{RoleKey, Secret32, role_key};
    let key = |r: RoleKey, e: u8| role_key(r, &Secret32::from_bytes([e + 9 + r as u8; 32]));
    let held = |e: u8| osis_engine::sync::HeldSync { epoch: osis_crypto::Epoch::new(u64::from(e), [0; 32]).unwrap(), sync_pk: key(RoleKey::Sync, e).verifying_key().to_bytes(), proof: [e + 1; 32], sync: key(RoleKey::Sync, e), deposit: None };
    let head = osis_blob::Head::new(S.tid, vec![osis_blob::HeadSync { sync: Some(key(RoleKey::Sync, 1).verifying_key()), deposit: None, step_keys: vec![[1; 32]] }], vec![key(RoleKey::Write, 1).verifying_key()]);
    let rc = osis_engine::sync::ReadCredentials { head: Some(std::sync::Arc::new(head)), held: vec![held(1), held(0)], ..Default::default() };
    let mut r = Side::new(1);
    r.set(S, Some(osis_sync::opens::holds::Creds { holding: Some(osis_sync::types::Holding::Read), ..osis_sync::opens::holds::Creds::reader(&rc, &[]) }));
    let (mut adv, _) = Adv::dials(&mut r, account(9), [2; 32]);
    let hit = |adv: &Adv, e: u8| OfferItem::Hit { hit: adv.hit_on(&[e + 1; 32], &S), sig: None, level: osis_proto::Level::Sync };
    assert_eq!(adv.offer(&mut r, vec![hit(&adv, 0)])[0].code, Code::OK, "head 0's sync proof shown");
}




// ---- NetOpen controls (the NetOpen TLA model (removed; git history), ON_*): the hostile cases ----

/// A store K at `head` that Adv dials keeping no record, then Hits once (`hit_once`).
fn store_dialed_by_adv(head: &StepKeys, ch_adv: [u8; 32]) -> (Side, Adv) {
    let mut k = Side::new(3);
    k.set(K, Some(store(head)));
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), ch_adv);
    hit_once(&mut k, &mut adv);
    (k, adv)
}

/// Adv's Hit on the sync proof of a step it holds the secret of.
fn proof_hit(adv: &Adv, st: &StepKeys) -> OfferItem {
    OfferItem::Hit { hit: adv.hit_on(&st.proof, &K), sig: None, level: osis_proto::Level::Sync }
}

/// Streams' word that outdated member S on `conn` was served out at the service it has now.
fn served(h: &mut Side, conn: osis_sync::types::ConnId, s: Unit) {
    let mark = h.opens.members(conn)[&s].outdated.as_ref().expect("an outdated member").mark;
    h.opens.reported(osis_sync::opens::Reported::Served(conn, s, mark));
}

/// Adv Hits nothing K shows, so K indexes the Hits its filter makes possible now: what it shows
/// later must not take an entry of that index for proof.
fn hit_once(h: &mut Side, adv: &mut Adv) {
    assert_eq!(adv.offer(h, vec![OfferItem::Hit { hit: [0; 32], sig: None, level: osis_proto::Level::Sync }])[0].code, Code::DECLINED);
}

/// The Units sizes (round, n) and list pages in `sent`.
fn sizes_and_lists(sent: &[(osis_sync::types::ConnId, Msg)]) -> (Vec<(u64, u64)>, usize) {
    let units: Vec<&Msg> = sent.iter().map(|(_, m)| m).filter(|m| m.kind() == 52).collect();
    let sizes = units.iter().filter_map(|m| match m {
        Msg::Units { kind: osis_proto::UnitsKind::Size, n, round, .. } => Some((*round, *n)),
        _ => None,
    });
    let lists = units.iter().filter(|m| matches!(m, Msg::Units { kind: osis_proto::UnitsKind::List, .. })).count();
    (sizes.collect(), lists)
}

// spec/sync-opens.md §4 (Listing: rounds): the two sizes of one round decide who lists; a size of
// a round already paired or earlier is ignored, and one of a later round is answered by this
// side's size of it, and listed again. Without rounds a second size pairs with nothing or with
// an earlier one, and neither side, or both, lists.
#[test]
fn each_listing_round_pairs_its_own_sizes() {
    let s0 = StepKeys::new(1, 0);
    let (mut k, mut adv) = store_dialed_by_adv(&s0, [2; 32]);
    let id = adv.id();
    adv.send(&mut k, Msg::Offer { id, items: vec![proof_hit(&adv, &s0)] });
    assert_eq!(sizes_and_lists(&k.sent()), (vec![], 0), "open here alone: nothing listed (spec/sync-opens.md §4 Listing)");
    adv.send(&mut k, Msg::Units { tid: K.tid, kind: osis_proto::UnitsKind::Open, n: 1, round: 0, units: Vec::new(), more: false, at: None });
    // the store names its one kept unit itself, outside its size (spec/sync-opens.md §4 Listing)
    assert_eq!(sizes_and_lists(&k.sent()), (vec![(1, 0)], 0), "round 1 begins once both state it open");
    let size = |round, n| Msg::Units { tid: K.tid, kind: osis_proto::UnitsKind::Size, n, round, units: Vec::new(), more: false, at: None };
    adv.send(&mut k, size(1, 5));
    assert_eq!(sizes_and_lists(&k.sent()), (vec![], 1), "the side naming fewer lists");
    adv.send(&mut k, size(1, 5));
    assert_eq!(sizes_and_lists(&k.sent()), (vec![], 0), "a round paired already: ignored");
    adv.send(&mut k, size(2, 5));
    assert_eq!(sizes_and_lists(&k.sent()), (vec![(2, 0)], 1), "a later round: answered and listed");
    adv.send(&mut k, size(1, 0));
    assert_eq!(sizes_and_lists(&k.sent()), (vec![], 0), "an earlier round: ignored");
}

// spec/sync-opens.md §4 (Listing), spec/wire.md §11.2 (Units): each list or name page is answered
// by one answer page, an empty one where the receiver holds no open there, so a page sent while
// the peer's open closed leaves the answers in order.
#[test]
fn a_page_within_no_open_here_is_answered_empty() {
    let s0 = StepKeys::new(1, 0);
    let (mut k, mut adv) = store_dialed_by_adv(&s0, [2; 32]);
    adv.send(&mut k, Msg::Units { tid: K.tid, kind: osis_proto::UnitsKind::Name, n: 0, round: 0, units: vec![(K.name(), Some(SourceClass::Store))], more: false, at: None });
    let answers: Vec<Msg> = k.sent().into_iter().map(|(_, m)| m).filter(|m| matches!(m, Msg::Units { kind: osis_proto::UnitsKind::Answer, .. })).collect();
    assert!(matches!(&answers[..], [Msg::Units { units, .. }] if units.is_empty()), "{answers:?}");
}

// spec/sync-opens.md §4 (Listing: rounds), §3 (Statements: kept within an open here): Adv opens K
// and sizes round 3, naming within it, before K opens (K refused its answer, say); K keeps none
// of that round's statements, so once it opens it begins round 4, where Adv names again (fails
// with K answering round 3: Adv's statements of it are lost and the two sets differ).
#[test]
fn a_round_sized_before_this_side_opens_is_begun_anew_once_it_opens() {
    let s0 = StepKeys::new(1, 0);
    let (mut k, mut adv) = store_dialed_by_adv(&s0, [2; 32]);
    let units = |kind, n, round, units| Msg::Units { tid: K.tid, kind, n, round, units, more: false, at: None };
    adv.send(&mut k, units(osis_proto::UnitsKind::Open, 1, 0, vec![]));
    adv.send(&mut k, units(osis_proto::UnitsKind::Size, 5, 3, vec![]));
    adv.send(&mut k, units(osis_proto::UnitsKind::Name, 0, 0, vec![(K.name(), Some(SourceClass::Store))]));
    k.sent();
    let id = adv.id();
    adv.send(&mut k, Msg::Offer { id, items: vec![proof_hit(&adv, &s0)] });
    assert_eq!(sizes_and_lists(&k.sent()).0, vec![(4, 0)], "K begins the next round at its open");
}

// promise: own-proof-opens
// spec/sync-opens.md §4: the sync proof of a step off this side's path proves nothing.
#[test]
fn an_older_steps_proof_proves_nothing() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let (mut k, mut adv) = store_dialed_by_adv(&s0, [2; 32]);
    k.set(K, Some(store(&s1)));
    let a = adv.offer(&mut k, vec![OfferItem::Hit { hit: adv.hit_on(&s0.proof, &K), sig: None, level: osis_proto::Level::Sync }]);
    assert_eq!(a[0].code, Code::DECLINED);
    assert!(!k.open(adv.peer, &K));
}

// ON_endhead (spec/sync-opens.md §6): an open by a sync proof is re-judged at a rotation.
#[test]
fn a_proof_open_ends_at_a_rotation() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let (mut k, mut adv) = store_dialed_by_adv(&s0, [2; 32]);
    assert_eq!(adv.offer(&mut k, vec![OfferItem::Hit { hit: adv.hit_on(&s0.proof, &K), sig: None, level: osis_proto::Level::Sync }])[0].code, Code::OK);
    adv.find(&mut k, K.tid, SourceClass::Store);
    k.set(K, Some(store_with(&s1, &[&s0])));
    assert!(k.opens.members(adv.peer)[&K].outdated.is_some(), "outdated");
}

// spec/sync-opens.md §6 (Service: the union of what supersedes each proven epoch): a holder
// behind by two rotations proving s0, then s1, is served what supersedes both, an older proof
// again changing nothing; its proof of the head makes the open whole.
#[test]
fn an_outdated_open_serves_what_supersedes_every_proven_epoch() {
    let (s0, s1, s2) = (StepKeys::new(1, 0), StepKeys::new(1, 1), StepKeys::new(1, 2));
    let mut k = Side::new(3);
    k.table.set(K, Some(store_with(&s2, &[&s1, &s0])));
    for (n, st) in [(0, &s0), (1, &s1), (2, &s2)] {
        k.table.epochs.insert(st.pk(), n);
    }
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    let epoch = |k: &Side, adv: &Adv| k.opens.members(adv.peer)[&K].outdated.as_ref().map(|e| e.at.iter().map(|(_, x)| x.n()).collect::<Vec<_>>());
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
    adv.find(&mut k, K.tid, SourceClass::Store);
    assert_eq!(epoch(&k, &adv), Some(vec![0]), "outdated at its proof's epoch");
    adv.offer(&mut k, vec![proof_hit(&adv, &s1)]);
    k.settle();
    assert_eq!(epoch(&k, &adv), Some(vec![0, 1]), "a newer proof, not of the head: both served");
    adv.offer(&mut k, vec![proof_hit(&adv, &s0)]);
    k.settle();
    assert_eq!(epoch(&k, &adv), Some(vec![0, 1]), "an older proof again changes nothing");
    adv.offer(&mut k, vec![proof_hit(&adv, &s2)]);
    k.settle();
    assert_eq!(epoch(&k, &adv), None, "the head's proof: whole");
}

// spec/sync-opens.md §6 (Served out, `served`), NetMember MN_linger: an outdated open whose peer
// holds no role closes once streams says its member was served everything it is served, and
// stays closed: the same proof Hit again adds nothing; a holder the roster still names keeps its
// open (it opens whole once it catches up). A rotation superseding the proven epoch anew (a
// concurrent rotation's: what it serves may grow) moves the service mark and opens it again,
// outdated, with no exchange (failed while an outdated open stayed for good, its member told and
// read at every reconnect).
#[test]
fn an_outdated_open_served_out_closes_until_its_mark_moves() {
    let (s0, s1, s2) = (StepKeys::new(1, 0), StepKeys::new(1, 1), StepKeys::new(1, 2));
    for removed in [false, true] {
        let mut k = Side::new(3);
        k.table.set(K, Some(store_with(&s1, &[&s0])));
        for (n, st) in [(0, &s0), (1, &s1), (2, &s2)] {
            k.table.epochs.insert(st.pk(), n);
        }
        if removed {
            k.table.removed.insert(K.tid);
        }
        k.settle();
        let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
        hit_once(&mut k, &mut adv);
        assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
        adv.find(&mut k, K.tid, SourceClass::Store);
        assert!(k.opens.members(adv.peer)[&K].outdated.is_some(), "outdated at its proof's epoch");
        served(&mut k, adv.peer, K);
        k.settle();
        let sent = k.sent();
        if !removed {
            assert!(k.opens.members(adv.peer)[&K].outdated.is_some(), "a holder behind keeps its outdated open");
            continue;
        }
        assert!(!k.open(adv.peer, &K), "served out, a removed holder's open closes");
        assert!(sent.iter().any(|(_, m)| matches!(m, Msg::Units { tid, kind: osis_proto::UnitsKind::Open, n: 0, .. } if *tid == K.tid)), "stated closed: {sent:?}");
        adv.send(&mut k, Msg::Units { tid: K.tid, kind: osis_proto::UnitsKind::Answer, n: 0, round: 0, units: Vec::new(), more: false, at: None });
        adv.offer(&mut k, vec![proof_hit(&adv, &s0)]);
        k.settle();
        let sent = k.sent();
        assert!(!sent.iter().any(|(_, m)| matches!(m, Msg::Units { tid, kind: osis_proto::UnitsKind::Open, n, .. } if *tid == K.tid && *n != 0)), "its proof again opens nothing: {sent:?}");
        // a concurrent rotation superseding s0 comes to be held with a new head
        k.table.marks.insert(K.tid, [1; 32]);
        k.set(K, Some(store_with(&s2, &[&s1, &s0])));
        // what it serves may have grown: open again, no Hit
        adv.find(&mut k, K.tid, SourceClass::Store);
        assert!(k.opens.members(adv.peer).get(&K).is_some_and(|m| m.outdated.is_some()), "outdated again: {:?}", k.opens.members(adv.peer));
    }
}


// spec/sync-opens.md §6 (Served out: every outdated member shared within the open was served out
// at its service): a unit shared within two outdated opens, served out, counts for both. One
// open closing moves the opens it is shared within and nothing it is served, so streams is told
// nothing of it and reports nothing again (failed while any change of a member dropped the
// report: the second open stayed for good, its removed holder waited for and its connection kept).
#[test]
fn a_unit_served_out_within_two_opens_counts_for_each() {
    let q = Unit::kept(Tid::from_bytes([6; 15]));
    let z = Unit::kept(Tid::from_bytes([7; 15]));
    let (s0, s1, t0, t1) = (StepKeys::new(1, 0), StepKeys::new(1, 1), StepKeys::new(2, 0), StepKeys::new(2, 1));
    let mut k = Side::new(3);
    k.table.set(K, Some(store_with(&s1, &[&s0])));
    k.table.set(q, Some(store_with(&t1, &[&t0])));
    k.table.set_unit(z, Some((osis_sync::types::Holding::Unread, &[(K.tid, osis_base::Role::Sync), (q.tid, osis_base::Role::Sync)])));
    for (n, st) in [(0, &s0), (1, &s1), (0, &t0), (1, &t1)] {
        k.table.epochs.insert(st.pk(), n);
    }
    k.table.removed.extend([K.tid, q.tid]);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
    adv.find(&mut k, K.tid, SourceClass::Store);
    assert_eq!(adv.offer(&mut k, vec![OfferItem::Hit { hit: adv.hit_on(&t0.proof, &q), sig: None, level: osis_proto::Level::Sync }])[0].code, Code::OK);
    adv.find(&mut k, q.tid, SourceClass::Store);
    let via = |k: &Side, s: &Unit| k.opens.members(adv.peer).get(s).map(|m| (m.outdated.is_some(), m.via.len()));
    assert_eq!((via(&k, &K), via(&k, &q), via(&k, &z)), (Some((true, 1)), Some((true, 1)), Some((true, 2))), "each outdated, the third shared within both opens");
    served(&mut k, adv.peer, z);
    served(&mut k, adv.peer, K);
    k.moved.clear();
    k.settle();
    assert!(!k.open(adv.peer, &K), "the first open, its members served out, closes");
    assert_eq!(via(&k, &z), Some((true, 1)), "the third is shared within the second alone");
    assert!(!k.moved.iter().any(|m| matches!(m, Moved::Joined(_, s) | Moved::Left(_, s, _) | Moved::Outdated(_, s) if *s == z)), "what it is served did not move: streams is told nothing of it: {:?}", k.moved);
    served(&mut k, adv.peer, q);
    k.settle();
    assert!(!k.open(adv.peer, &q) && !k.open(adv.peer, &z), "the second open, its members served out, closes too: {:?}", k.opens.members(adv.peer));
}

// spec/sync-opens.md §6 (Served out: every outdated member shared within the open was served
// out, no listing under way): served out is judged as the open's members and found state move,
// not only as a member is reported. The one member not served out leaves, and the open closes;
// an open found sharing nothing closes as it is found (failed while only a report or a verdict
// judged it: either open stayed until its mark next moved).
#[test]
fn an_open_is_served_out_as_its_last_unserved_member_leaves_or_it_is_found_sharing_nothing() {
    let z = Unit::kept(Tid::from_bytes([7; 15]));
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let closed = |sent: &[(osis_sync::types::ConnId, Msg)]| sent.iter().any(|(_, m)| matches!(m, Msg::Units { tid, kind: osis_proto::UnitsKind::Open, n: 0, .. } if *tid == K.tid));
    for shared in [true, false] {
        let mut k = Side::new(3);
        k.table.set(K, Some(store_with(&s1, &[&s0])));
        k.table.set_unit(z, Some((osis_sync::types::Holding::Unread, &[(K.tid, osis_base::Role::Sync)])));
        k.table.epochs.insert(s0.pk(), 0);
        k.table.epochs.insert(s1.pk(), 1);
        k.table.removed.insert(K.tid);
        k.settle();
        let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
        hit_once(&mut k, &mut adv);
        assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
        k.sent();
        adv.find_naming(&mut k, K.tid, shared.then_some(SourceClass::Store));
        if !shared {
            assert!(k.opens.members(adv.peer).is_empty() && closed(&k.sent()), "found sharing nothing: served out");
            continue;
        }
        served(&mut k, adv.peer, K);
        k.settle();
        assert!(k.open(adv.peer, &z) && !closed(&k.sent()), "a member not served out holds the open");
        k.table.set_unit(z, None);
        k.settle();
        assert!(!k.open(adv.peer, &K) && closed(&k.sent()), "it left: every member left is served out");
    }
}

// spec/sync-opens.md §6 (Served out: `served` is the service mark now): a member reported served
// out was served the service it had then. Where the service moves before the report is read (a
// rotation superseding the proven epoch anew, held in the same step), the member is not served
// out at the new mark (failed while a report read after the move counted for the service of the
// step that read it: the open closed with what the mark's move added never served).
#[test]
fn a_member_served_out_at_a_service_since_moved_is_not_served_out() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut k = Side::new(3);
    k.table.set(K, Some(store_with(&s1, &[&s0])));
    k.table.epochs.insert(s0.pk(), 0);
    k.table.epochs.insert(s1.pk(), 1);
    k.table.removed.insert(K.tid);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
    adv.find(&mut k, K.tid, SourceClass::Store);
    let was = k.opens.members(adv.peer)[&K].outdated.clone().expect("outdated at its proof's epoch");
    k.opens.reported(osis_sync::opens::Reported::Served(adv.peer, K, was.mark));
    k.table.marks.insert(K.tid, [1; 32]);
    let mut c = store_with(&s1, &[&s0]);
    c.superseding = [1; 32];
    k.set(K, Some(c));
    let now = k.opens.members(adv.peer).get(&K).and_then(|m| m.outdated.clone());
    assert!(now.as_ref().is_some_and(|n| n.mark != was.mark), "what it is served moved, and it is not served out at that: {now:?}");
    k.opens.reported(osis_sync::opens::Reported::Served(adv.peer, K, now.unwrap().mark));
    k.settle();
    assert!(!k.open(adv.peer, &K), "served out at the service it has now");
}

// spec/sync-opens.md §6 (`served`: a join is due after the peer told an entry served it as not
// held): a report of served out that streams took back counts for nothing, the service unmoved
// (failed while a taken-back report still counted: the open closed before the join serving the
// entry again merged).
#[test]
fn a_served_out_report_taken_back_does_not_count() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut k = Side::new(3);
    k.table.set(K, Some(store_with(&s1, &[&s0])));
    k.table.epochs.insert(s0.pk(), 0);
    k.table.epochs.insert(s1.pk(), 1);
    k.table.removed.insert(K.tid);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
    adv.find(&mut k, K.tid, SourceClass::Store);
    served(&mut k, adv.peer, K);
    k.opens.reported(osis_sync::opens::Reported::Unserved(adv.peer, K));
    k.settle();
    assert!(k.open(adv.peer, &K), "taken back: not served out");
    served(&mut k, adv.peer, K);
    k.settle();
    assert!(!k.open(adv.peer, &K), "served out once reported again");
}

// spec/sync-opens.md §6 (outdated: superseding entries judged per entry from what this node holds now),
// spec/sync-streams.md §4 (Outdated members: told outdated again as what it is served grows); Routes
// RT_grows: the superseding entries of an open outdated at s0 grow (a concurrent rotation superseding s0,
// logged before it could be judged one), its credential and the head as they were: the member is
// told outdated again, so its peer joins again from where it stands and takes the entry its stream
// passed (failed while an outdated open's service was judged once, from its credential alone).
#[test]
fn an_outdated_member_whose_superseding_entries_grow_is_told_outdated_again() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut k = Side::new(3);
    k.table.set(K, Some(store_with(&s1, &[&s0])));
    k.table.epochs.insert(s0.pk(), 0);
    k.table.epochs.insert(s1.pk(), 1);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
    adv.find(&mut k, K.tid, SourceClass::Store);
    let was = k.opens.members(adv.peer)[&K].outdated.clone();
    assert!(was.as_ref().is_some_and(|e| !e.at.is_empty()), "outdated at its proof's epoch");
    k.moved.clear();
    k.table.marks.insert(K.tid, [1; 32]);
    let mut c = store_with(&s1, &[&s0]);
    c.superseding = [1; 32];
    k.set(K, Some(c));
    let now = k.opens.members(adv.peer)[&K].outdated.clone();
    assert!(now.as_ref().is_some_and(|e| Some(&e.at) == was.as_ref().map(|w| &w.at)) && now != was, "same epoch, what it serves grew: {now:?}");
    assert!(k.moved.iter().any(|m| matches!(m, Moved::Outdated(c, s) if *c == adv.peer && *s == K)), "told outdated again: {:?}", k.moved);
}

// spec/sync-opens.md §6 (outdated); Routes RT_grows (randomized differential): over random moves of what
// decides the superseding entries, of the head and of which epochs are held, an outdated member's service
// is always the one its credential's epoch and the superseding entries held now give, and every move of
// it is told (failed while an outdated open kept the service it was first judged at).
#[test]
fn an_outdated_members_service_follows_its_superseding_entries() {
    let keys: Vec<StepKeys> = (0..3).map(|n| StepKeys::new(1, n)).collect();
    for seed in 0..40u64 {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut k = Side::new(3);
        k.table.set(K, Some(store_with(&keys[1], &[&keys[0]])));
        k.table.epochs.insert(keys[1].pk(), 1);
        k.table.epochs.insert(keys[0].pk(), 0);
        k.settle();
        let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
        hit_once(&mut k, &mut adv);
        assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &keys[0])])[0].code, Code::OK);
        adv.find(&mut k, K.tid, SourceClass::Store);
        let mut seen = k.opens.members(adv.peer)[&K].outdated.clone();
        let mut head = 1;
        for step in 0..12 {
            k.moved.clear();
            match next() % 3 {
                0 => drop(k.table.marks.insert(K.tid, [(next() % 3) as u8; 32])),
                1 => head = 1 + (next() % 2) as usize,
                _ => drop(k.table.epochs.insert(keys[2].pk(), 2)),
            }
            let mut c = store_with(&keys[head], &keys[..head].iter().collect::<Vec<_>>());
            c.superseding = [k.table.marks.get(&K.tid).map_or(0, |m| m[0]); 32];
            k.set(K, Some(c));
            let Some(m) = k.opens.members(adv.peer).get(&K).map(|m| m.outdated.clone()) else { break };
            let want = osis_sync::opens::holds::Holds::outdated(&mut k.table, &K.tid, &Credential::SyncProof(keys[0].pk()), None);
            assert_eq!(m.as_ref().map(|x| x.at.clone()), Some(want.at.into_iter().collect()), "seed {seed} step {step}: served as held now");
            let told = k.moved.iter().any(|x| matches!(x, Moved::Outdated(c, s) if *c == adv.peer && *s == K));
            assert_eq!(told, m != seen, "seed {seed} step {step}: each move told, none other");
            seen = m;
        }
    }
}

// spec/sync-opens.md §6 (Served out at the service mark): a proof whose epoch is not held here
// serves nothing, so a removed holder's open by it is served out at once; once its epoch comes to
// be held (what it serves may grow) the mark moves and the open is outdated again, no Hit needed.
#[test]
fn a_proof_of_an_epoch_not_held_opens_again_once_held() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut k = Side::new(3);
    k.table.set(K, Some(store_with(&s1, &[&s0])));
    k.table.epochs.insert(s1.pk(), 1);
    k.table.removed.insert(K.tid);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
    adv.find(&mut k, K.tid, SourceClass::Store);
    served(&mut k, adv.peer, K);
    k.settle();
    assert!(!k.open(adv.peer, &K), "served out");
    adv.send(&mut k, Msg::Units { tid: K.tid, kind: osis_proto::UnitsKind::Answer, n: 0, round: 0, units: Vec::new(), more: false, at: None });
    k.sent();
    // a new head with s0's epoch held, the rotations superseding it as they were
    let s2 = StepKeys::new(1, 2);
    k.table.epochs.insert(s0.pk(), 0);
    k.table.epochs.insert(s2.pk(), 2);
    k.set(K, Some(store_with(&s2, &[&s1, &s0])));
    let sent = k.sent();
    assert!(sent.iter().any(|(_, m)| matches!(m, Msg::Units { tid, kind: osis_proto::UnitsKind::Open, n: 1, .. } if *tid == K.tid)), "its epoch held: open again: {sent:?}");
}


/// Store `a` at step 1 keeps `n` things in a blind store and holds no role for `b` on any; store `b` never
/// acts on its removal: it holds step 0 alone, so every open is outdated at `a`. Once each member
/// is served out (`Reported::Served`), the pair reconnects with nothing changed: `a`'s opens work,
/// its members on the new connection and the Hits `b` sends.
fn removed_reconnect(n: u8) -> (osis_sync::opens::Work, usize, usize) {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let ks: Vec<Unit> = (0..n).map(|i| Unit::kept(Tid::from_bytes([i; 15]))).collect();
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    a.table.epochs.insert(s0.pk(), 0);
    a.table.epochs.insert(s1.pk(), 1);
    for k in &ks {
        a.table.set(*k, Some(store_with(&s1, &[&s0])));
        a.table.removed.insert(k.tid);
        b.table.set(*k, Some(store(&s0)));
    }
    let mut p = Pair::new(a, b, account(1), account(2));
    p.settle();
    assert!(ks.iter().all(|k| p.a.opens.members(p.ca).get(k).is_some_and(|m| m.outdated.is_some())), "outdated at a");
    for k in &ks {
        served(&mut p.a, p.ca, *k);
    }
    p.settle();
    assert!(p.a.opens.members(p.ca).is_empty() && p.b.opens.members(p.cb).is_empty(), "served out: closed both sides");
    p.close();
    let before = p.a.opens.work();
    let delivered = p.log.len();
    p.connect(2, account(1), account(2));
    p.run();
    let hits = p.log[delivered..].iter().filter(|(ab, m)| !ab && matches!(m, Msg::Offer { .. })).map(|(_, m)| offered_hits(&[(p.cb, m.clone())])).sum();
    (since(p.a.opens.work(), before), p.a.opens.members(p.ca).len(), hits)
}

// spec/sync-opens.md §6 (Served out), §5 (Testing: a Hit refused is tried again only once P is
// re-marked): a removed store that never acts on its removal, once
// served out, costs a reconnect as much at 10n things as at n: no outdated member is told or read
// again, and it Hits nothing (failed while an outdated open stayed for good: one member per thing
// at each reconnect).
#[test]
fn a_removed_store_served_out_reconnects_flat() {
    let (small, large) = (removed_reconnect(10), removed_reconnect(100));
    assert_eq!((small.1, small.2), (0, 0), "no member, no Hit: {small:?}");
    // the record, read from its rows at the take, judges each sharing point it holds proofs of once
    // (what decides their service may have moved while it was out of memory); nothing else grows
    let flat = |x: &(osis_sync::opens::Work, usize, usize)| (x.0.beacons, x.0.tested, x.0.creds, x.1, x.2);
    assert_eq!(flat(&small), flat(&large));
}

// promise: own-proof-opens
// spec/sync-opens.md §5 (Opening: a credential below an outdated open's level replaces it, the units
// needing that level staying ended): a reader lowered to sync Hits
// its sync proof, of the head, on its read open outdated by the read rotation; the thing unit, which
// needs read, stays served what ends its read epoch, never whole (failed while the replacement
// made the open whole at read under a sync credential).
#[test]
fn a_lower_credential_never_serves_a_higher_open() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut k = Side::new(3);
    k.table.set(S, Some(reader(&s1, std::slice::from_ref(&s0))));
    k.table.epochs.insert(s0.read, 0);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    let read = OfferItem::Hit { hit: adv.hit_on(&s0.read, &S), sig: None, level: osis_proto::Level::Read };
    assert_eq!(adv.offer(&mut k, vec![read])[0].code, Code::OK);
    adv.find(&mut k, S.tid, SourceClass::Reader);
    let ended = |k: &Side, adv: &Adv| k.opens.members(adv.peer).get(&S).map(|m| m.outdated.as_ref().map(|e| e.at.iter().map(|(r, x)| (*r, x.n())).collect::<Vec<_>>()));
    assert_eq!(ended(&k, &adv), Some(Some(vec![(osis_base::Role::Read, 0)])), "an older read proof: outdated at read");
    let sync = proof_hit(&adv, &s1);
    assert_eq!(adv.offer(&mut k, vec![sync])[0].code, Code::OK);
    k.settle();
    assert_eq!(ended(&k, &adv), Some(Some(vec![(osis_base::Role::Read, 0)])), "the sync proof of the head serves the thing unit nothing more");
}

// spec/sync-opens.md §5 (Opening: the units needing the open's level stay served what the replaced
// credential serves them), §6 (an outdated open whose credential comes back to the head is whole
// again): as above, then the replaced read proof's epoch is the head again (a side switched back,
// spec/validity.md §5.2): the thing unit is served whole (failed while the replaced proof's
// service was kept as it stood at the replacement: a switched writer's write reached no peer).
#[test]
fn a_replaced_read_proof_back_at_the_head_serves_whole() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut k = Side::new(3);
    k.table.set(S, Some(reader(&s1, std::slice::from_ref(&s0))));
    k.table.epochs.insert(s0.read, 0);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    let read = OfferItem::Hit { hit: adv.hit_on(&s0.read, &S), sig: None, level: osis_proto::Level::Read };
    assert_eq!(adv.offer(&mut k, vec![read])[0].code, Code::OK);
    adv.find(&mut k, S.tid, SourceClass::Reader);
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s1)])[0].code, Code::OK);
    k.settle();
    let ended = |k: &Side, adv: &Adv| k.opens.members(adv.peer).get(&S).map(|m| m.outdated.as_ref().map(|e| e.at.iter().map(|(r, x)| (*r, x.n())).collect::<Vec<_>>()));
    assert_eq!(ended(&k, &adv), Some(Some(vec![(osis_base::Role::Read, 0)])), "replaced: outdated at the read proof's epoch");
    k.table.set(S, Some(reader(&s0, std::slice::from_ref(&s1))));
    k.settle();
    assert_eq!(ended(&k, &adv), Some(None), "the read proof of the head again: whole");
}

// spec/sync-opens.md §5 (Opening: a Hit accepted on an outdated open replaces its credential where
// the new one is of the head here): as `a_lower_credential_never_serves_a_higher_open`, then this
// side tests its head's read proof, which the peer's filter shows, and the peer accepts: the
// thing unit is served whole (failed while the tester took a sync credential's open at read as
// whole whatever its read service: a writer's write never reached an admin it reconnected to).
#[test]
fn a_read_proof_of_the_head_answered_serves_an_open_below_its_level_whole() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut k = Side::new(3);
    k.table.set(S, Some(reader(&s1, std::slice::from_ref(&s0))));
    k.table.epochs.insert(s0.read, 0);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    let read = OfferItem::Hit { hit: adv.hit_on(&s0.read, &S), sig: None, level: osis_proto::Level::Read };
    assert_eq!(adv.offer(&mut k, vec![read])[0].code, Code::OK);
    adv.find(&mut k, S.tid, SourceClass::Reader);
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s1)])[0].code, Code::OK);
    k.settle();
    let ended = |k: &Side, adv: &Adv| k.opens.members(adv.peer).get(&S).map(|m| m.outdated.as_ref().map(|e| e.at.iter().map(|(r, x)| (*r, x.n())).collect::<Vec<_>>()));
    assert_eq!(ended(&k, &adv), Some(Some(vec![(osis_base::Role::Read, 0)])));
    k.sent();
    adv.filter(&mut k, &[s1.read], &S);
    let Some(Msg::Offer { id, .. }) = of_kind(&k.sent(), 37).pop() else { panic!("S's head read proof Hit") };
    let tag = adv.tag_on(&s1.read, &S);
    adv.send(&mut k, Msg::Shared { id, items: vec![osis_proto::SharedItem { code: Code::OK, tag: Some(tag), sig: None, level: osis_proto::Level::Read }], at: None });
    k.settle();
    assert_eq!(ended(&k, &adv), Some(None), "the head's read proof: whole");
}

// spec/sync-opens.md §4 (One open rule: a credential per level), §6 (Serving): a peer holding S
// as a stub Hits an older read proof, then an older sync proof: S, needing sync, is served what
// supersedes the sync proof's epoch, the rotation boxing the peer's next sync key (failed while an
// open held one credential and an outdated read proof kept an outdated sync proof out: a reader
// lowered to sync and its sync epoch rotated was never served its next sync key).
#[test]
fn a_stub_is_served_by_the_sync_credential_beside_an_outdated_read_proof() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut k = Side::new(3);
    k.table.set(S, Some(reader(&s1, std::slice::from_ref(&s0))));
    k.table.epochs.insert(s0.read, 0);
    k.table.epochs.insert(s0.pk(), 0);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    let read = OfferItem::Hit { hit: adv.hit_on(&s0.read, &S), sig: None, level: osis_proto::Level::Read };
    assert_eq!(adv.offer(&mut k, vec![read])[0].code, Code::OK);
    adv.find(&mut k, S.tid, SourceClass::Stub);
    let ended = |k: &Side, adv: &Adv| k.opens.members(adv.peer).get(&S).map(|m| m.outdated.as_ref().map(|e| e.at.iter().map(|(r, x)| (*r, x.n())).collect::<Vec<_>>()));
    assert_eq!(ended(&k, &adv), Some(Some(vec![(osis_base::Role::Read, 0)])), "an older read proof alone");
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
    k.settle();
    assert!(ended(&k, &adv).flatten().is_some_and(|v| v.contains(&(osis_base::Role::Sync, 0))), "served what supersedes the older sync proof too: {:?}", ended(&k, &adv));
}

// spec/sync-opens.md §3 (`changed_at`: a node that stops holding S drops S from every record in
// the step that stops it), spec/sync-set.md §3 (Stopping): S leaving while no connection holds the
// record drops the member there, and what the other modules keep of it for that record goes
// (`Moved::Gone`), whether its credentials went to none or its rows were shredded while it stays
// synced (left and synced again before a settle saw it go).
#[test]
fn s_leaving_the_sync_set_while_away_drops_it_from_the_record() {
    for shred in [false, true] {
        let mut p = readers();
        let rid = p.a.opens.record(p.ca).unwrap();
        p.close();
        p.a.settle();
        p.a.moved.clear();
        if shred {
            p.a.store.shred(&S).unwrap();
        } else {
            p.a.table.set(S, None);
        }
        p.a.settle();
        assert!(p.a.opens.member_at(osis_sync::store::Source::Record(rid), &S).is_none(), "shred {shred}");
        assert!(p.a.moved.contains(&Moved::Gone(rid, S)), "shred {shred}: {:?}", p.a.moved);
    }
}

// spec/sync-set.md §3 (Stopping), spec/sync-opens.md §6 (Positions): S shredded and synced again
// before a settle saw it go rejoins from the start, never at where it stood before the shred:
// connected, it leaves keeping nothing and the peer hears it named gone, then named again; away,
// what is kept of it for the record goes.
#[test]
fn s_shredded_and_synced_again_rejoins_from_the_start() {
    for connected in [true, false] {
        let mut p = readers();
        assert!(p.a.open(p.ca, &S), "connected {connected}");
        let rid = p.a.opens.record(p.ca);
        p.a.reported(p.ca, S, 7);
        if !connected {
            p.close();
            p.a.settle();
        }
        p.a.store.shred(&S).unwrap();
        p.a.moved.clear();
        p.b.moved.clear();
        p.a.settle();
        if connected {
            p.run();
            assert!(p.log.iter().any(|(by_a, m)| *by_a && matches!(m, Msg::Units { kind: osis_proto::UnitsKind::Name, units, .. } if units.contains(&(S.name(), None)))), "named gone: {:?}", p.log);
            assert!(p.a.moved.iter().any(|m| matches!(m, Moved::Left(c, s, at) if *c == p.ca && *s == S && at.how == Leaving::Forgot)), "a keeps nothing: {:?}", p.a.moved);
            assert!(p.b.moved.contains(&Moved::Joined(p.cb, S)), "shared again at b: {:?}", p.b.moved);
        } else {
            let rid = osis_sync::store::Source::Record(rid.unwrap());
            assert!(p.a.moved.iter().any(|m| matches!(m, Moved::Gone(r, s) if osis_sync::store::Source::Record(*r) == rid && *s == S)), "what is kept of it goes: {:?}", p.a.moved);
            p.connect(2, account(1), account(2));
            p.run();
        }
        assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S), "connected {connected}: shared again");
    }
}

/// The work done at a side since `before`.
fn since(w: osis_sync::opens::Work, before: osis_sync::opens::Work) -> osis_sync::opens::Work {
    osis_sync::opens::Work { rejudged: w.rejudged - before.rejudged, beacons: w.beacons - before.beacons, tested: w.tested - before.tested, creds: w.creds - before.creds }
}

/// Two readers sharing `n` units at step keys `st`, all open.
fn two_readers(n: u8, st: &StepKeys) -> Pair {
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    for i in 0..n {
        a.table.set(sid(i), Some(reader(st, &[])));
        b.table.set(sid(i), Some(reader(st, &[])));
    }
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert!((0..n).all(|i| p.a.open(p.ca, &sid(i))));
    p
}

// ---- work in proportion to change (notes/principles.md, Check scaling) ----

/// Two readers sharing `n` units, all open; then one unit's credentials move on both.
/// The work of that change, at each side.
fn change_one_of(n: u8) -> osis_sync::opens::Work {
    let st = StepKeys::new(1, 0);
    let mut p = two_readers(n, &st);
    let before = p.a.opens.work();
    let next = StepKeys::new(1, 1);
    p.a.table.set(sid(0), Some(reader(&next, std::slice::from_ref(&st))));
    p.b.table.set(sid(0), Some(reader(&next, std::slice::from_ref(&st))));
    p.settle();
    assert!(p.a.open(p.ca, &sid(0)));
    since(p.a.opens.work(), before)
}

// spec/sync-opens.md §6: a change of one unit's credentials re-judges, tests and filters that
// unit alone: the same work at n and 10n units held.
#[test]
fn a_credential_change_costs_the_same_at_n_and_10n() {
    let (small, large) = (change_one_of(10), change_one_of(100));
    assert_eq!(small, large);
    assert!(small.rejudged >= 1 && small.creds == 1, "{small:?}");
}

// A change of one unit costs in proportion to the connections, not the units times them:
// the honest side holds `n` units and `c` silent connections.
fn change_with_conns(n: u8, c: u64) -> u64 {
    let st = StepKeys::new(1, 0);
    let mut r = Side::new(1);
    for i in 0..n {
        r.table.set(sid(i), Some(reader(&st, &[])));
    }
    r.settle();
    for k in 0..c {
        let peer = osis_sync::types::ConnId(ConnIdBit::ACCEPTED | (100 + k));
        let (_, bb) = binds([k as u8; 32], [0xee; 32], [0x77; 32]);
        r.pipe.binds.insert(peer, (bb, Proven::default()));
        r.take(peer, osis_sync::session::Incoming::Proved);
        r.take(peer, incoming(Msg::NoRecord { id: osis_proto::limits::NO_RECORD_ID }));
    }
    r.sent();
    let before = r.opens.work().beacons;
    r.set(sid(0), Some(reader(&st, &[])));
    r.opens.work().beacons - before
}

use osis_sync::types::ConnId as ConnIdBit;

#[test]
fn a_credential_change_costs_per_connection_not_per_unit() {
    assert_eq!(change_with_conns(10, 2), change_with_conns(100, 2));
    assert_eq!(change_with_conns(10, 20), 10 * change_with_conns(10, 2));
}

// promise: own-proof-opens
// spec/sync-opens.md §5 (opening): an Offer opens only a unit whose Hit the peer answered with a
// valid tag: an OK with no valid tag (a hostile answer to a filter's false positive) opens nothing.
#[test]
fn no_open_of_s_without_a_valid_tag() {
    let st = StepKeys::new(1, 0);
    let mut r = Side::new(1);
    r.set(S, Some(reader(&st, &[])));
    let (mut adv, _) = Adv::dials(&mut r, account(9), [2; 32]);
    adv.filter(&mut r, &[st.proof], &S);
    let sent = r.sent();
    let Some(Msg::Offer { id, .. }) = of_kind(&sent, 37).pop() else { panic!("an Offer") };
    adv.send(&mut r, Msg::Shared { id, items: vec![osis_proto::SharedItem { code: Code::OK, tag: Some([0; 32]), sig: None, level: osis_proto::Level::Sync }], at: None });
    assert!(!r.open(adv.peer, &S));
}

// promise: peer-word-bounded
// spec/wire.md §11.2 (Beacons): a whole filter narrower than its entry count needs (one that
// would make every beacon a Hit), or additions past the whole one's entries, is answered 2 and
// closes the connection.
#[test]
fn a_filter_too_dense_closes_the_connection() {
    let all: Vec<u64> = (0..256).collect();
    let mut r = Side::new(1);
    let (mut adv, _) = Adv::dials(&mut r, Proven::default(), [2; 32]);
    let id = adv.id();
    adv.send(&mut r, Msg::Beacons { id, generation: 1, base: None, f: 8, lo: 0, hi: 256, gcs: osis_proto::filter::encode_gcs(&all, 0), more: false });
    assert!(r.sent().iter().any(|(_, m)| *m == Msg::Error { id, code: Code::MALFORMED }));
    assert!(!r.pipe.closed.is_empty());
    let mut r = Side::new(1);
    let (mut adv, _) = Adv::dials(&mut r, Proven::default(), [2; 32]);
    let id = adv.id();
    adv.send(&mut r, Msg::Beacons { id, generation: 1, base: None, f: 8, lo: 0, hi: 256, gcs: osis_proto::filter::encode_gcs(&[5], 0), more: false });
    let id = adv.id();
    adv.send(&mut r, Msg::Beacons { id, generation: 2, base: Some(1), f: 8, lo: 0, hi: 256, gcs: osis_proto::filter::encode_gcs(&[6, 7], 0), more: false });
    assert!(r.sent().iter().any(|(_, m)| *m == Msg::Error { id, code: Code::MALFORMED }));
    assert!(!r.pipe.closed.is_empty());
}

// notes/decode-bounds.md (spec/wire.md §11.2 Beacons): a stranger's filter, whole, arriving page by
// page, and with additions, is held as coded: about what it sent, never 8 B an entry
#[test]
fn a_peers_filter_is_held_as_sent() {
    let entries = |n: u64, salt: u64, f: u8| {
        let mut v: Vec<u64> = (0..n).map(|i| osis_proto::filter::beacon_value(&osis_base::hash::hash(&[salt.to_le_bytes(), i.to_le_bytes()].concat()), f)).collect();
        v.sort_unstable();
        v
    };
    let n = 1u64 << 14;
    let f = osis_proto::filter::filter_width(n as usize);
    let mut r = Side::new(1);
    let (mut adv, _) = Adv::dials(&mut r, Proven::default(), [2; 32]);
    let whole = entries(n, 0, f);
    let mut sent = 0;
    let pages = osis_proto::filter::pages(&whole, f, 2048);
    assert!(pages.len() > 2);
    let conn = adv.peer;
    // a generation arriving grows as a vector does (up to twice its bytes, and its index); one
    // arrived is held at its size
    let held = |r: &Side, sent: usize, growing: bool| {
        let (count, bytes) = r.opens.peer_filter_held(conn);
        let bound = if growing { 3 * sent } else { sent * 3 / 2 };
        assert!(bytes <= bound + 64, "{bytes} B held for {count} entries, {sent} B sent");
        count
    };
    let id = adv.id();
    for p in &pages {
        sent += p.gcs.len();
        adv.send(&mut r, Msg::Beacons { id, generation: 1, base: None, f, lo: p.lo, hi: p.hi, gcs: p.gcs.clone(), more: p.more });
        held(&r, sent, p.more);
    }
    assert_eq!(held(&r, sent, false), n);
    for g in 2..4u64 {
        let add = entries(n / 4, g, f);
        let gcs = osis_proto::filter::encode_gcs(&add, 0);
        sent += gcs.len();
        let id = adv.id();
        adv.send(&mut r, Msg::Beacons { id, generation: g, base: Some(g - 1), f, lo: 0, hi: 1 << f, gcs, more: false });
    }
    assert!(r.pipe.closed.is_empty());
    assert_eq!(held(&r, sent, false), n + n / 2);
}

// spec/sync-opens.md §3 (pair key): a dialer the listener proved a thing to sends Resume; a
// listener the dialer proved nothing to (its policy proved none, `Policy::identify`) answers
// Error 1, the dialer sends NoRecord, and the shared set runs keeping no record at either side.
#[test]
fn a_resume_from_a_dialer_proving_nothing_runs_unkept() {
    let mut p = reader_pair(Proven::default(), account(2));
    p.run();
    let from_b: Vec<&Msg> = p.log.iter().filter(|(a, _)| !a).map(|(_, m)| m).collect();
    assert!(from_b.iter().any(|m| matches!(m, Msg::Error { code: Code::REFUSED, .. })), "Error 1");
    assert!(p.log.iter().any(|(a, m)| *a && matches!(m, Msg::NoRecord { .. })), "then NoRecord");
    assert!(p.a.opens.record(p.ca).is_none() && p.b.opens.record(p.cb).is_none());
    assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S));
}

// spec/sync-opens.md §3 (pair key): two nodes that each proved a thing keep one record, whether
// or not either held anything of the other's before.
#[test]
fn strangers_proving_things_keep_a_record() {
    let mut p = Pair::new(Side::new(1), Side::new(2), account(1), account(2));
    p.run();
    assert!(p.a.opens.record(p.ca).is_some() && p.b.opens.record(p.cb).is_some());
}

/// `a` holds `n` units, `b` one of them; they share it, close and connect again with nothing
/// changed. The work of the reconnect at `a`.
fn reconnect_with(n: u8) -> osis_sync::opens::Work {
    let st = StepKeys::new(1, 0);
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    for i in 0..n {
        a.table.set(sid(i), Some(reader(&st, &[])));
    }
    b.table.set(sid(0), Some(reader(&st, &[])));
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &sid(0)));
    p.close();
    let before = p.a.opens.work();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &sid(0)));
    since(p.a.opens.work(), before)
}

// spec/sync-opens.md §3 (records): a peer with a record reconnecting with nothing changed costs the same
// whatever else this node syncs: no beacon of what the two do not share.
#[test]
fn a_reconnect_costs_the_same_at_n_and_10n() {
    assert_eq!(reconnect_with(10), reconnect_with(100));
}

/// Delivers what both sides of `p` sent on every connection between them (a's `n` is b's
/// `ACCEPTED | n` and the other way round), until none flows. A side's last messages before it
/// closed still go; none reach a side that closed its end.
fn route_all(p: &mut Pair) {
    route_with(p, |_, _, m| Some(m));
}

/// `route_all`, each message passed through `f` (whether a sent it, the sender's end of its
/// connection; none: lost).
fn route_with(p: &mut Pair, mut f: impl FnMut(bool, osis_sync::types::ConnId, Msg) -> Option<Msg>) {
    use osis_sync::types::ConnId;
    let peer = |c: ConnId| ConnId(c.0 ^ ConnId::ACCEPTED);
    for _ in 0..500 {
        let (fa, fb) = (p.a.sent(), p.b.sent());
        if fa.is_empty() && fb.is_empty() {
            return;
        }
        for (c, m) in fa {
            if !p.b.pipe.closed.iter().any(|(x, _)| *x == peer(c))
                && let Some(m) = f(true, c, m)
            {
                p.b.take(peer(c), incoming(m));
            }
        }
        for (c, m) in fb {
            if !p.a.pipe.closed.iter().any(|(x, _)| *x == peer(c))
                && let Some(m) = f(false, c, m)
            {
                p.a.take(peer(c), incoming(m));
            }
        }
    }
    panic!("opens storm");
}

/// A second connection between the readers of `readers()`, `b` dialing `a` at `rank`.
fn second_connection(p: &mut Pair, rank: u8) -> (osis_sync::types::ConnId, osis_sync::types::ConnId) {
    use osis_sync::types::ConnId;
    let (cb, ca) = (ConnId(2), ConnId(ConnId::ACCEPTED | 2));
    let (bb, ba) = binds_at([0x5c; 32], [0x6d; 32], [0x4a; 32], rank);
    p.b.pipe.binds.insert(cb, (bb, account(1)));
    p.a.pipe.binds.insert(ca, (ba, account(2)));
    p.a.take(ca, osis_sync::session::Incoming::Proved);
    p.b.take(cb, osis_sync::session::Incoming::Proved);
    route_all(p);
    (ca, cb)
}

// spec/sync-opens.md §1 (one connection per pair): two connections of one record, whoever dialed
// each: the one of better route rank stays and the other closes at both ends; the shared set is
// the winner's.
#[test]
fn a_better_route_wins_the_pair() {
    let mut p = readers();
    let (ca1, cb1) = (p.ca, p.cb);
    let (ca2, cb2) = second_connection(&mut p, 0);
    assert!(p.a.pipe.closed.iter().any(|(c, _)| *c == ca1) && p.b.pipe.closed.iter().any(|(c, _)| *c == cb1), "the direct one closed at both ends");
    assert!(!p.a.pipe.closed.iter().any(|(c, _)| *c == ca2) && !p.b.pipe.closed.iter().any(|(c, _)| *c == cb2));
    assert_eq!((p.a.opens.lost_to(ca1), p.b.opens.lost_to(cb1)), (Some(ca2), Some(cb2)));
    assert!(p.a.open(ca2, &S) && p.b.open(cb2, &S) && !p.a.open(ca1, &S));
    assert!(p.a.moved.iter().any(|m| matches!(m, Moved::Released(c, _) if *c == ca1)), "the loser lets the record go");
}

// spec/sync-opens.md §1 (one connection per pair): among two of one rank the one with the smaller
// order hash stays, the same one at both ends whatever order they arrived in.
#[test]
fn the_order_hash_breaks_a_tie_alike_at_both_ends() {
    let mut p = readers();
    let (ca1, cb1) = (p.ca, p.cb);
    let (ca2, cb2) = second_connection(&mut p, 1);
    let a_lost: Vec<_> = p.a.pipe.closed.iter().map(|(c, _)| *c).collect();
    let b_lost: Vec<_> = p.b.pipe.closed.iter().map(|(c, _)| *c).collect();
    assert_eq!(a_lost.len(), 1, "one closed: {a_lost:?}");
    let pairs = [(ca1, cb1), (ca2, cb2)];
    let lost = pairs.iter().find(|(a, _)| a_lost.contains(a)).unwrap();
    assert_eq!(b_lost, [lost.1], "the same connection at both ends");
}

// spec/sync-opens.md §1 (one connection per pair): a dialer restarted while its old connection
// still stands at the listener (its close never arrived) dials again: of the two the listener
// holds, both dialed by the peer, the later stays whatever the order hash, and the shared set runs
// on it. Several challenge sets, so the order hash falls both ways.
#[test]
fn a_redial_replaces_the_connection_its_dialer_gave_up() {
    for n in 2..10u64 {
        let mut p = readers();
        let old = p.cb;
        p.a.restart();
        p.connect(n, account(1), account(2));
        p.run();
        let b_lost: Vec<_> = p.b.pipe.closed.iter().map(|(c, _)| *c).collect();
        assert_eq!(b_lost, [old], "the old one closed (n {n})");
        assert!(p.a.pipe.closed.is_empty(), "the redial stands (n {n})");
        assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S), "open on the redial (n {n})");
    }
}

/// Readers of S proving `pa` and `pb` that dial each other at once: a dials b (connection 1),
/// b dials a (connection 2), both proved, nothing routed yet. a's and b's ends of connection 2.
fn crossed(pa: Proven, pb: Proven) -> (Pair, (osis_sync::types::ConnId, osis_sync::types::ConnId)) {
    use osis_sync::types::ConnId;
    let mut p = reader_pair(pa.clone(), pb.clone());
    let (cb2, ca2) = (ConnId(2), ConnId(ConnId::ACCEPTED | 2));
    let (bb, ba) = binds([0x5c; 32], [0x6d; 32], [0x4a; 32]);
    p.b.pipe.binds.insert(cb2, (bb, pa));
    p.a.pipe.binds.insert(ca2, (ba, pb));
    p.a.take(ca2, osis_sync::session::Incoming::Proved);
    p.b.take(cb2, osis_sync::session::Incoming::Proved);
    (p, (ca2, cb2))
}

/// Of the two connections (`crossed`, routed), one closed, the same one at both ends, and S is
/// open on the other at both ends: the other's (a, b) ends.
fn one_closed(p: &Pair, ca2: osis_sync::types::ConnId, cb2: osis_sync::types::ConnId) -> (osis_sync::types::ConnId, osis_sync::types::ConnId) {
    let a_lost: Vec<_> = p.a.pipe.closed.iter().map(|(c, _)| *c).collect();
    let b_lost: Vec<_> = p.b.pipe.closed.iter().map(|(c, _)| *c).collect();
    let pairs = [(p.ca, p.cb), (ca2, cb2)];
    assert_eq!(a_lost.len(), 1, "one closed: {a_lost:?}");
    let (lost, kept) = if a_lost[0] == pairs[0].0 { (pairs[0], pairs[1]) } else { (pairs[1], pairs[0]) };
    assert_eq!(b_lost, [lost.1], "the same connection at both ends");
    assert!(p.a.open(kept.0, &S) && p.b.open(kept.1, &S));
    kept
}

/// The records a side's store holds.
fn records_held(x: &Side) -> Vec<osis_sync::types::RecordId> {
    x.store.with_read(|t| t.records_all()).unwrap().into_iter().map(|r| r.id).collect()
}

// spec/sync-opens.md §1 (one connection per pair), §3 (One record per pair): crossed first dials
// make a record per connection; the closing one's record goes at both ends, so each side keeps
// one record of the other, the kept connection's.
#[test]
fn crossed_first_dials_keep_one_record() {
    let (mut p, (ca2, cb2)) = crossed(account(1), account(2));
    route_all(&mut p);
    let kept = one_closed(&p, ca2, cb2);
    for (x, conn) in [(&p.a, kept.0), (&p.b, kept.1)] {
        assert_eq!(records_held(x).into_iter().map(Some).collect::<Vec<_>>(), [x.opens.record(conn)], "one record of the peer, the kept connection's");
    }
}

/// Where a side loses power in the step that settles crossed connections 1 and 2.
#[derive(Clone, Copy, Debug)]
enum PairCrash {
    None,
    /// `a` (true) or `b` before taking the message that settles the pair: as if it never came.
    Before(bool),
    /// `a` or `b` taking it, before the step's end (`crash_taking`): what the step wrote at once
    /// (a new record) stays, its records' writes and what it sent are lost.
    Inside(bool),
}

// spec/sync-opens.md §3 (One record per pair), spec/sync-set.md §3 (To be waited for): crossed
// dials, connection 2 (of worse route rank) running its shared set first, so S is a member of its
// record at both ends; connection 1 then settles the pair and connection 2 closes. A side losing
// power before or inside the step that settles it at its end keeps connection 2's record, and
// one end may hold a record the other dropped; the pair's next connection leaves one record at
// each end. Then b stops reading S: once its statement ends S, a waits on b for S no more, as with
// one connection all along (a record left holding S would hold that wait until evicted).
#[test]
fn a_crash_settling_crossed_dials_leaves_one_record() {
    use osis_sync::types::ConnId;
    for crash in [PairCrash::None, PairCrash::Before(true), PairCrash::Before(false), PairCrash::Inside(true), PairCrash::Inside(false)] {
        let mut p = reader_pair(account(1), account(2));
        let (ca1, cb1) = (p.ca, p.cb);
        let (cb2, ca2) = (ConnId(2), ConnId(ConnId::ACCEPTED | 2));
        let (bb, ba) = binds_at([0x5c; 32], [0x6d; 32], [0x4a; 32], 2);
        p.b.pipe.binds.insert(cb2, (bb, account(1)));
        p.a.pipe.binds.insert(ca2, (ba, account(2)));
        p.a.take(ca2, osis_sync::session::Incoming::Proved);
        p.b.take(cb2, osis_sync::session::Incoming::Proved);
        // connection 2 runs alone (connection 1's Resume held back)
        let held: Vec<(ConnId, Msg)> = p.a.sent().into_iter().filter(|(c, _)| *c == ca1).collect();
        route_all(&mut p);
        assert!(p.a.open(ca2, &S) && p.b.open(cb2, &S), "{crash:?}: S open on connection 2");
        // connection 1's Resume: b settles the pair, answering; then a settles it on the answer
        let settle = |x: &mut Side, conn: ConnId, m: Msg, at: Option<bool>| match at {
            Some(true) => x.restart(),
            Some(false) => x.crash_taking(conn, incoming(m)),
            None => x.take(conn, incoming(m)),
        };
        let at = |side: bool| match crash {
            PairCrash::Before(s) if s == side => Some(true),
            PairCrash::Inside(s) if s == side => Some(false),
            _ => None,
        };
        let crashed = |side: bool| at(side).is_some();
        for (_, m) in held.into_iter().filter(|(_, m)| matches!(m, Msg::Resume { .. })) {
            settle(&mut p.b, cb1, m, at(false));
        }
        if !crashed(false) {
            let answer: Vec<Msg> = p.b.sent().into_iter().filter(|(c, m)| *c == cb1 && matches!(m, Msg::Resumed { .. })).map(|(_, m)| m).collect();
            for m in answer {
                settle(&mut p.a, ca1, m, at(true));
            }
        }
        // every connection ends (a side that lost power has none)
        for (x, ends) in [(&mut p.a, [ca1, ca2]), (&mut p.b, [cb1, cb2])] {
            for c in ends {
                x.closed(c);
            }
            x.sent();
        }
        p.connect(3, account(1), account(2));
        p.run();
        assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S), "{crash:?}: S open on the next connection");
        for (x, conn) in [(&p.a, p.ca), (&p.b, p.cb)] {
            assert_eq!(records_held(x).into_iter().map(Some).collect::<Vec<_>>(), [x.opens.record(conn)], "{crash:?}: one record of the peer, the connection's");
        }
        p.b.reported(p.cb, S, 5);
        p.b.set(S, None);
        p.run();
        assert!(!p.a.open(p.ca, &S), "{crash:?}: b's statement ended S");
        assert!(!wait_s(&p), "{crash:?}: a waits on b for S no more");
    }
}

/// `a` and `b` share `n` units, close, both restart (opens started from their stores) and
/// connect again with nothing changed. The bytes of every message the reconnect sent.
pub(crate) fn restart_reconnect_bytes(n: u8) -> usize {
    let st = StepKeys::new(1, 0);
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    for i in 1..=n {
        for x in [&mut a, &mut b] {
            x.table.set(sid(i), Some(reader(&st, &[])));
        }
    }
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert!((1..=n).all(|i| p.a.open(p.ca, &sid(i)) && p.b.open(p.cb, &sid(i))));
    let changed: Vec<u64> = (1..=n).map(|i| p.a.opens.changed_at(&sid(i).tid)).collect();
    p.close();
    p.a.restart();
    p.b.restart();
    assert_eq!((1..=n).map(|i| p.a.opens.changed_at(&sid(i).tid)).collect::<Vec<_>>(), changed, "changed_at is durable: a restart advances nothing");
    p.log.clear();
    p.connect(2, account(1), account(2));
    p.run();
    assert!((1..=n).all(|i| p.a.open(p.ca, &sid(i)) && p.b.open(p.cb, &sid(i))), "the record's members are open again");
    assert!(p.a.moved.iter().any(|m| matches!(m, Moved::Taken(c, ..) if *c == p.ca)), "the record is taken: each stands where it holds it");
    assert!(!p.a.moved.iter().any(|m| matches!(m, Moved::Joined(..) | Moved::Left(..))), "no member moves: {:?}", p.a.moved);
    assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: Some(_), .. })), "the record resumed");
    assert!(!p.log.iter().any(|(_, m)| matches!(m, Msg::Units { .. } | Msg::Offer { .. })), "nothing stated, nothing tested: {:?}", p.log);
    assert!(p.a.opens.agreed(p.ca) && p.b.opens.agreed(p.cb));
    p.log.iter().map(|(_, m)| m.encode().len()).sum()
}

// spec/sync-opens.md §3 (Record position), §6 (Incarnations: of the record): a names a unit in
// the open both share and b acknowledges it; then one side is restored from a backup taken before that, with no cursor in
// play (opens alone). The restored record holds no position the other side was given there, so
// it counts as lost (a listener answers no record; a dialer drops it and closes), and the next
// take is a first contact: both share the unit again.
#[test]
fn a_record_restored_from_before_an_acknowledgement_is_lost() {
    for restore_dialer in [false, true] {
        let st = StepKeys::new(1, 0);
        let mut a = Side::new(1);
        let mut b = Side::new(2);
        for x in [&mut a, &mut b] {
            x.table.set(sid(1), Some(reader(&st, &[])));
        }
        let mut p = Pair::new(a, b, account(1), account(2));
        p.run();
        assert!(p.a.open(p.ca, &sid(1)) && p.b.open(p.cb, &sid(1)));
        let backup = if restore_dialer { p.a.backup() } else { p.b.backup() };
        for x in [&mut p.a, &mut p.b] {
            x.table.set(sid(2), Some(reader(&st, &[])));
        }
        p.settle();
        assert!(p.a.open(p.ca, &sid(2)) && p.b.open(p.cb, &sid(2)), "named and acknowledged");
        p.close();
        if restore_dialer {
            p.a.restore(&backup);
            p.b.restart();
        } else {
            p.b.restore(&backup);
            p.a.restart();
        }
        p.log.clear();
        p.connect(2, account(1), account(2));
        p.run();
        if restore_dialer {
            assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: Some(_), at: Some(_), .. })), "b resumed, naming a position");
            assert!(!p.a.opens.agreed(p.ca), "a's record lost: closed");
            p.close();
            p.connect(3, account(1), account(2));
            p.run();
        } else {
            assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: None, .. })), "b holds no record a's position names");
        }
        assert!(p.a.open(p.ca, &sid(2)) && p.b.open(p.cb, &sid(2)), "shared again (dialer restored: {restore_dialer})");
        assert!(p.a.open(p.ca, &sid(1)) && p.b.open(p.cb, &sid(1)));
    }
}

// spec/sync-opens.md §3 (Record position), §6 (Incarnations: of the record), the randomized
// differential of the record rule: two sides name units on and off, back up, are restored from a
// backup, restart, lose answers and reconnect, in random order; after a last reconnect (and one
// more where a dialer found its record lost) each unit is shared at both sides exactly when both
// name it (NetMember `Agree`). Without the rule a restored side keeps an acknowledged statement
// lost (or lacks one) and the two disagree for good.
#[test]
fn random_restores_leave_both_sides_agreeing() {
    const UNITS: u8 = 3;
    for seed in 0..24u64 {
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut pick = |m: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % m
        };
        let st = StepKeys::new(1, 0);
        let mut a = Side::new(1);
        let mut b = Side::new(2);
        for y in [&mut a, &mut b] {
            y.table.set(sid(1), Some(reader(&st, &[])));
        }
        let mut named = [[true, false, false], [true, false, false]];
        let mut p = Pair::new(a, b, account(1), account(2));
        p.run();
        let mut backups: [Option<Backup>; 2] = [None, None];
        let mut n = 1;
        let again = |p: &mut Pair, n: &mut u64| {
            p.close();
            *n += 1;
            p.connect(*n, account(1), account(2));
            p.run();
            // a dialer finding its record lost closed: the next connection is a first contact
            if !p.a.opens.agreed(p.ca) {
                p.close();
                *n += 1;
                p.connect(*n, account(1), account(2));
                p.run();
            }
        };
        let mut script = Vec::new();
        for _ in 0..14 {
            let (side, roll) = (pick(2) as usize, pick(6));
            script.push((side, roll));
            let y = if side == 0 { &mut p.a } else { &mut p.b };
            match roll {
                0 | 1 => {
                    let k = pick(UNITS as u64) as usize;
                    named[side][k] = !named[side][k];
                    y.set(sid(k as u8 + 1), named[side][k].then(|| reader(&st, &[])));
                    p.run();
                }
                2 => backups[side] = Some(y.backup()),
                3 => {
                    if let Some(bk) = &backups[side] {
                        p.close();
                        let y = if side == 0 { &mut p.a } else { &mut p.b };
                        y.restore(bk);
                        again(&mut p, &mut n);
                    }
                }
                4 => {
                    // answers lost on the way to the other side, then a reconnect
                    let k = pick(UNITS as u64) as usize;
                    named[side][k] = !named[side][k];
                    y.set(sid(k as u8 + 1), named[side][k].then(|| reader(&st, &[])));
                    loop {
                        let (fa, fb) = (p.a.sent(), p.b.sent());
                        if fa.is_empty() && fb.is_empty() {
                            break;
                        }
                        let lost = |m: &Msg| matches!(m, Msg::Units { kind: osis_proto::UnitsKind::Answer, .. });
                        for (_, m) in fa.into_iter().filter(|(c, m)| *c == p.ca && !(side == 1 && lost(m))) {
                            p.b.take(p.cb, incoming(m));
                        }
                        for (_, m) in fb.into_iter().filter(|(c, m)| *c == p.cb && !(side == 0 && lost(m))) {
                            p.a.take(p.ca, incoming(m));
                        }
                    }
                    again(&mut p, &mut n);
                }
                _ => {
                    p.close();
                    p.a.restart();
                    p.b.restart();
                    again(&mut p, &mut n);
                }
            }
        }
        again(&mut p, &mut n);
        for k in 0..UNITS {
            let s = sid(k + 1);
            let both = named[0][k as usize] && named[1][k as usize];
            assert!(p.a.open(p.ca, &s) == both && p.b.open(p.cb, &s) == both, "seed {seed}, unit {k}: named {named:?}, shared at a {} at b {}; script (side, roll) {script:?}", p.a.open(p.ca, &s), p.b.open(p.cb, &s));
        }
    }
}

// spec/sync-opens.md §3 (Statements: a statement is unacknowledged from the step that makes it):
// a opens S and states it; b writes the statement and its answer is lost with the connection.
// Away, a stops following S: its open is closed, as b last acknowledged it. a states it again
// (failed while a side stated only an open that was not the acknowledged one: b held a's open
// and its units for good, S a member there and not at a).
#[test]
fn an_open_whose_answer_was_lost_is_stated_again_though_back_as_acknowledged() {
    let st = StepKeys::new(1, 0);
    let a = Side::new(1);
    let mut b = Side::new(2);
    b.table.set(sid(1), Some(reader(&st, &[])));
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert!(!p.b.open(p.cb, &sid(1)), "a follows nothing yet");
    p.a.set(sid(1), Some(reader(&st, &[])));
    route_with(&mut p, |from_a, _, m| (from_a || !matches!(m, Msg::Units { kind: osis_proto::UnitsKind::Answer, .. })).then_some(m));
    assert!(p.b.open(p.cb, &sid(1)), "b wrote a's open and its units");
    p.close();
    p.a.set(sid(1), None);
    p.log.clear();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: Some(_), .. })), "the record resumed");
    assert!(p.log.iter().any(|(from_a, m)| *from_a && matches!(m, Msg::Units { kind: osis_proto::UnitsKind::Open, n: 0, .. })), "a states its close: {:?}", p.log);
    assert!(!p.b.open(p.cb, &sid(1)), "b holds a's open no more");
}

// spec/sync-opens.md §3 (Record position: the count moves at a statement made, which carries
// it), §6 (Incarnations: of the record): a closes S and b acknowledges it; a is then restored
// from before that close, holding S as its backup did. Its record holds its open acknowledged,
// as its open is now, and no statement unanswered, so by its record it owes nothing, and b holds
// it closed. b names the position a's close carried, the restored record does not hold it, and
// the pair starts over on its next connection (failed while only the peer's statements moved a position: the record
// resumed, S shared at a and never at b).
#[test]
fn a_record_restored_from_before_a_statement_it_made_is_lost() {
    let st = StepKeys::new(1, 0);
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    for x in [&mut a, &mut b] {
        x.table.set(sid(1), Some(reader(&st, &[])));
    }
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &sid(1)) && p.b.open(p.cb, &sid(1)));
    let backup = p.a.backup();
    p.a.set(sid(1), None);
    p.run();
    assert!(!p.b.open(p.cb, &sid(1)), "a's close is acknowledged");
    p.close();
    p.a.table.set(sid(1), Some(reader(&st, &[])));
    p.a.restore(&backup);
    p.log.clear();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.a.pipe.closed.iter().any(|(c, why)| *c == p.ca && why.contains("older")), "a's record does not hold the position b names: {:?}", p.a.pipe.closed);
    p.close();
    p.connect(3, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &sid(1)) && p.b.open(p.cb, &sid(1)), "shared at both from the start");
}

// spec/sync-opens.md §5 (Testing: a whole generation after additions on a base not held is
// tested whole): the claimant tested its claim key against a filter not showing it; the store
// then shows it in an addition, which the claimant acknowledges, its Hit lost with the
// connection. The claimant is restored from before the addition: its record holds the claim key
// tested and no entry of it, the store's additions name a base it lacks, and the whole filter
// that follows has no new entry (failed while a whole generation tested nothing anew: the claim
// key never Hit again).
#[test]
fn a_whole_filter_after_a_base_not_held_is_tested_whole() {
    let s0 = StepKeys::new(1, 0);
    let claim = claim_key();
    let mut g = Side::new(1);
    let mut k = Side::new(2);
    g.table.set(K, Some(claimant(&s0, &claim)));
    k.table.set(K, Some(store(&s0)));
    let mut p = Pair::new(g, k, account(1), account(2));
    p.run();
    assert!(!p.a.open(p.ca, &K), "nothing shown: no open");
    let backup = p.a.backup();
    p.b.set(K, Some(store_claiming(&s0, &[claim.verifying_key().to_bytes()])));
    let mut hit = false;
    route_with(&mut p, |from_a, _, m| {
        let lost = from_a && matches!(m, Msg::Offer { .. });
        hit |= lost;
        (!lost).then_some(m)
    });
    assert!(hit, "the claimant Hit the claim key the addition showed");
    p.close();
    p.a.restore(&backup);
    p.log.clear();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: Some(_), .. })), "the record resumed");
    assert!(p.log.iter().any(|(from_a, m)| !from_a && matches!(m, Msg::Beacons { base: None, .. })), "a whole filter followed: {:?}", p.log);
    assert!(p.a.open(p.ca, &K) && p.b.open(p.cb, &K), "the claim key is Hit against the whole filter");
}

// spec/sync-opens.md §3 (Record position: the count moves at a credential a Hit adds, the Shared
// carrying it), §6 (Incarnations: of the record): the store accepts the claimant's Hit and the
// two open statements are lost with the connection, so no statement moved the store's position
// or gave it. The store is restored from before the Hit, its filter showing the claim key
// already: the claimant names the position the answer gave, the restored record does not hold
// it, and the pair starts over (failed while only statements moved a position: the claimant
// kept a proof the store lacked, nothing showed it anew, and its open stood one-sided for good).
#[test]
fn a_record_restored_from_before_a_hit_it_accepted_is_lost() {
    let s0 = StepKeys::new(1, 0);
    let claim = claim_key();
    let mut g = Side::new(1);
    let mut k = Side::new(2);
    g.table.set(K, Some(claimant(&s0, &claim)));
    k.table.set(K, Some(store_claiming(&s0, &[claim.verifying_key().to_bytes()])));
    let mut p = Pair::new(g, k, account(1), account(2));
    let mut held = Vec::new();
    route_with(&mut p, |from_a, _, m| {
        if from_a && matches!(m, Msg::Offer { .. }) {
            held.push(m);
            return None;
        }
        Some(m)
    });
    assert_eq!(held.len(), 1, "the claimant's Hit, held back");
    let backup = p.b.backup();
    for m in held {
        p.b.take(p.cb, incoming(m));
    }
    let mut at = None;
    route_with(&mut p, |_, _, m| {
        if let Msg::Shared { at: Some(x), .. } = &m {
            at = Some(*x);
        }
        (!matches!(m, Msg::Units { .. })).then_some(m)
    });
    assert!(at.is_some(), "the Hit's answer carries the store's position");
    p.close();
    p.b.restore(&backup);
    p.log.clear();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: None, .. })), "the store's record does not hold the position named: {:?}", p.log);
    assert!(p.a.open(p.ca, &K) && p.b.open(p.cb, &K), "opened again from the start");
}

// spec/sync-opens.md §3 (Record position: the incarnation before kept), §6 (Incarnations: a
// restart moves none): b restarts and acknowledges a unit under a new incarnation; after another
// restart it acknowledges one more, its answer lost. a names the earlier incarnation's position
// at Resume: still of b's record, so the record resumes and nothing is lost.
#[test]
fn a_position_of_an_earlier_incarnation_resumes() {
    let st = StepKeys::new(1, 0);
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    for x in [&mut a, &mut b] {
        x.table.set(sid(1), Some(reader(&st, &[])));
    }
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    let again = |p: &mut Pair, n: u64| {
        p.close();
        p.a.restart();
        p.b.restart();
        p.log.clear();
        p.connect(n, account(1), account(2));
        p.run();
        assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: Some(_), .. })), "resumed at connection {n}");
    };
    again(&mut p, 2);
    for x in [&mut p.a, &mut p.b] {
        x.table.set(sid(2), Some(reader(&st, &[])));
    }
    p.settle();
    assert!(p.b.open(p.cb, &sid(2)));
    again(&mut p, 3);
    // sid(3) opened and named; b acknowledges under a new incarnation, its answers lost
    for x in [&mut p.a, &mut p.b] {
        x.table.set(sid(3), Some(reader(&st, &[])));
    }
    p.a.settle();
    p.b.settle();
    let mut lost = 0;
    loop {
        let (fa, fb) = (p.a.sent(), p.b.sent());
        if fa.is_empty() && fb.is_empty() {
            break;
        }
        for (_, m) in fa.into_iter().filter(|(c, _)| *c == p.ca) {
            p.b.take(p.cb, incoming(m));
        }
        for (_, m) in fb.into_iter().filter(|(c, _)| *c == p.cb) {
            if matches!(m, Msg::Units { kind: osis_proto::UnitsKind::Answer, at: Some(_), .. }) {
                lost += 1;
            } else {
                p.a.take(p.ca, incoming(m));
            }
        }
    }
    assert!(lost > 0, "b answered");
    again(&mut p, 4);
    assert!(p.a.open(p.ca, &sid(3)) && p.b.open(p.cb, &sid(3)));
}

// spec/sync-opens.md §3 (records, `changed_at`; spec/sync-streams.md §3 Durability: the records
// are durable): a restart keeps the record and `changed_at`, so a reconnect after it is no first
// contact and costs the same at n and 10n shared units (but for the widths of the integers
// it names).
#[test]
fn a_restart_keeps_records_and_changed_at() {
    let (small, large) = (restart_reconnect_bytes(10), restart_reconnect_bytes(100));
    assert!(large <= small + 16, "{small} bytes at n, {large} at 10n");
}

// spec/sync-opens.md §3 (RECORD_BUDGET): past the budget the least recently used record no
// connection holds goes with every module's rows; the next connection is a first contact.
#[test]
fn an_evicted_record_goes_whole_and_is_a_first_contact() {
    use osis_sync::store::Source;
    let mut p = readers();
    let rid = p.a.opens.record(p.ca).unwrap();
    // rows of other modules in the record: a stand (store), a source's word (streams)
    let stand = osis_sync::store::Stand { at: osis_base::Time(1), logged: osis_base::BlobId([1; 32]), head: osis_blob::HeadId([2; 32]), ground: 0 };
    p.a.store.set_stand(Source::Record(rid), &S, b"body", Some(&stand)).unwrap();
    p.a.store.with_tx(|t| t.record_put_row(&rid, b'k', &S, &[3; 32], Vec::new())).unwrap();
    // in use: kept whatever the budget
    p.a.opens.set_record_budget(0);
    assert!(p.a.flush().is_empty(), "a record a connection holds stays");
    p.close();
    assert_eq!(p.a.flush(), Vec::<osis_sync::types::RecordId>::new(), "gone at the close's own flush");
    p.a.store.with_read(|t| {
        assert!(t.record(&rid)?.is_none());
        assert!(t.records_with_row(&S, b'M', b"", 10)?.is_empty(), "its members");
        assert!(t.record_get_wide_row(&rid, b'R', b"")?.is_none(), "its own state");
        assert!(t.records_with_row(&S, b'k', &[3; 32], 10)?.is_empty(), "streams' rows");
        Ok(())
    }).unwrap();
    assert_eq!(p.a.store.stand(Source::Record(rid), &S, b"body").unwrap(), None, "read's stand");
    p.a.settle();
    assert!(p.a.opens.member_at(Source::Record(rid), &S).is_none(), "gone from memory too");
    p.log.clear();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: None, .. })), "nothing to resume");
    assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Offer { .. })), "S is tested again");
    assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S));
}

// spec/sync-opens.md §3 (RECORD_BUDGET: a record in use is not dropped): a record a Resume in
// flight lists is in use, so eviction past the budget spares it and the answer finds it; at the
// listener a record evicted while the Resume is on its way matches nothing: a first contact.
#[test]
fn eviction_spares_a_record_a_resume_lists() {
    let mut p = readers();
    let rid = p.a.opens.record(p.ca).unwrap();
    p.close();
    p.log.clear();
    // a's Resume naming the record is on its way
    p.connect(2, account(1), account(2));
    p.a.opens.set_record_budget(0);
    assert!(p.a.flush().is_empty(), "listed in a Resume out: in use");
    p.run();
    assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: Some(_), .. })), "resumed");
    assert_eq!(p.a.opens.record(p.ca), Some(rid));
    assert!(!p.log.iter().any(|(_, m)| matches!(m, Msg::Offer { .. })), "no first contact");
    assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S));
    p.close();
    p.log.clear();
    p.connect(3, account(1), account(2));
    p.b.opens.set_record_budget(0);
    assert_eq!(p.b.flush().len(), 1, "the listener's record, no connection holding it, goes");
    p.run();
    assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: None, .. })), "nothing to resume");
    assert!(p.log.iter().any(|(_, m)| matches!(m, Msg::Offer { .. })), "S is tested again");
    assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S));
}

/// `a` and `b` read S and meet; `a` loses power at the end of the `k`-th step in which it takes a
/// message, before that step's records are written (`crash_taking`); then, with `leave`, `b`
/// stops reading S once the two share it, `a` crashing at that statement instead. Both connect again twice, `b` reading S again. Whether `a` crashed.
fn crash_before_flush(k: usize, leave: bool) -> bool {
    let st = StepKeys::new(1, 0);
    let mut p = reader_pair(account(1), account(2));
    let mut n = 0;
    let mut crashed = false;
    let mut left = false;
    'run: loop {
        let (fa, fb) = (p.a.sent(), p.b.sent());
        if fa.is_empty() && fb.is_empty() {
            if !leave || left {
                break;
            }
            // a stored up to position 5 of b's log; b stops reading S
            left = true;
            p.b.reported(p.cb, S, 5);
            p.b.set(S, None);
            continue;
        }
        for (c, m) in fa {
            if c == p.ca {
                p.b.take(p.cb, incoming(m));
            }
        }
        for (c, m) in fb {
            if c != p.cb {
                continue;
            }
            if n == k && (!leave || left) {
                p.a.crash_taking(p.ca, incoming(m));
                crashed = true;
                break 'run;
            }
            if !leave || left {
                n += 1;
            }
            p.a.take(p.ca, incoming(m));
        }
    }
    p.b.closed(p.cb);
    p.b.sent();
    p.a.closed(p.ca);
    if leave {
        p.b.set(S, Some(reader(&st, &[])));
    }
    for c in [2, 3] {
        p.a.moved.clear();
        p.log.clear();
        p.connect(c, account(1), account(2));
        p.run();
        assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S), "crash at step {k}: S open both ways");
        p.a.closed(p.ca);
        p.b.closed(p.cb);
        p.a.sent();
        p.b.sent();
    }
    assert!(!p.log.iter().any(|(_, m)| matches!(m, Msg::Units { .. } | Msg::Offer { .. })), "crash at step {k}: nothing left to state or test: {:?}", p.log);
    crashed
}

// spec/sync-opens.md §3 (records; statements) and spec/sync-streams.md §3 (Durability: partial
// loss is atomic per record): opens writes a record at its step's end, after what streams wrote
// in the step; a power loss at the end of any step, before that write, leaves an older record
// (spec/sync-opens.md §6 Of the record), and the next connections open S both ways with nothing
// left to state or test.
#[test]
fn a_crash_before_a_step_writes_its_records() {
    for leave in [false, true] {
        let mut k = 0;
        while crash_before_flush(k, leave) {
            k += 1;
            assert!(k < 50, "the exchange ends");
        }
        assert!(k > 1, "steps crashed: {k}");
    }
}

// ---- where a closed member stopped (spec/sync-opens.md §6 Positions) ----

// spec/sync-opens.md §4 (Source: a member's class is what its peer declared, whichever side's
// Hit opened S): two nodes keeping S in a blind store at one step, and a reader with a node keeping S
// unread, class each other alike whichever side's Offer arrives first; once the store reads S,
// the member closes and opens again, and both class each other readers.
#[test]
fn a_sources_class_is_its_declaration_whichever_hit_opens() {
    use SourceClass::{Reader, Store};
    let st = StepKeys::new(1, 0);
    let rd = || reader(&st, &[]);
    let class = |c: &osis_sync::opens::holds::Creds| if c.holding == Some(osis_sync::types::Holding::Unread) { Store } else { Reader };
    for (x, y) in [(store(&st), store(&st)), (rd(), store(&st)), (store(&st), rd())] {
        let mut a = Side::new(1);
        let mut b = Side::new(2);
        let want = (class(&y), class(&x));
        a.table.set(K, Some(x));
        b.table.set(K, Some(y));
        let mut p = Pair::new(a, b, Proven::default(), Proven::default());
        p.run();
        let first = p.log.iter().find(|(_, m)| matches!(m, Msg::Offer { .. })).map(|(by_a, _)| *by_a);
        assert_eq!(first, Some(true), "the dialer's Offer arrives first");
        let (ma, mb) = (&p.a.opens.members(p.ca)[&K], &p.b.opens.members(p.cb)[&K]);
        assert_eq!((ma.class, mb.class), want, "each side's class of the other is the other's own");
        assert_eq!((ma.own, mb.own), (want.1, want.0));
        // the side keeping S in a blind store comes to read it
        if want.0 == Store {
            p.b.set(K, Some(rd()));
            p.run();
            let (ma, mb) = (&p.a.opens.members(p.ca)[&K], &p.b.opens.members(p.cb)[&K]);
            assert_eq!((ma.class, mb.own), (Reader, Reader), "reopened at its new class");
        }
    }
}

/// The classes node `i` gives the sources of S proved by node `j`.
fn classes(w: &mut crate::harness::World, i: usize, j: usize, s: &Unit) -> Vec<SourceClass> {
    // a source is a node, named by its node thing
    let a = Some(w.engine(j).tid());
    w.status(i).get(s).map(|st| st.sources.values().filter(|x| x.src.node == a).map(|x| x.src.class).collect()).unwrap_or_default()
}

// spec/sync-opens.md §4 (Source: a source's class is what its peer declared, whether it keeps S
// unread, never which side's Hit opened S; a class that moves is a change of its naming, stated
// as any):
// nodes 1 and 2 keep S in a blind store and class each other a store; once node 2 writes S, node 2 classes
// node 1 a store and nodes 0 and 1 class node 2 a reader, after a reconnect and a restart too;
// and node 2's purge of its own write deletes it at node 1.
#[test]
fn a_sources_class_follows_what_the_peer_holds() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, three, value_ak};
    use osis_engine::Mutation;
    use SourceClass::{Reader, Store};
    let (mut w, t, s) = three(Gives::Syncs, 3);
    let s = Unit::kept(s);
    let all = |w: &mut crate::harness::World| [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)].map(|(i, j)| ((i, j), classes(w, i, j, &s)));
    let want = |two: SourceClass| [((0, 1), vec![Store]), ((0, 2), vec![two]), ((1, 0), vec![Reader]), ((1, 2), vec![two]), ((2, 0), vec![Reader]), ((2, 1), vec![Store])];
    assert_eq!(all(&mut w), want(Store), "both keep S in a blind store");
    let _ = crate::harness::play(&mut w, &[Grant(0, 0, 2, Gives::Writes), Run], String::new());
    assert_eq!(all(&mut w), want(Reader), "node 2 reads S");
    w.cut(1, 2);
    w.run();
    assert_eq!(all(&mut w), want(Reader), "after a reconnect");
    w.power_off(2);
    w.power_on(2);
    w.run();
    assert_eq!(all(&mut w), want(Reader), "after node 2 restarts");
    // node 2's purge of its own write deletes it at node 1, node 0 away
    let c = w.write(2, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &osis_base::Value::Str("by 2".into())).unwrap().purge_by(t, &value_ak(), osis_base::PurgeBy::AuthorOrAdmin).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    w.run();
    let at1 = |w: &mut crate::harness::World| w.store(1).entries(&s).unwrap().into_iter().filter(|e| w.engine(2).blob_commit(&e.blob) == Some(c)).count();
    assert!(at1(&mut w) > 0, "node 1 holds node 2's write");
    w.power_off(0);
    w.write(2, |e| {
        let mut m = Mutation::new();
        let now = e.wall();
        m.set(t, &osis_schema::core_types::PURGE, &now).unwrap();
        m.purge_commit(c, t, value_ak());
        e.commit(m).unwrap().unwrap();
    });
    w.run();
    assert_eq!(at1(&mut w), 0, "node 2 deleted its purged write at node 1");
}

// spec/sync-opens.md §4 (Source: a side declares its own class when it names S or answers it;
// which credential opened the open says nothing of the class): store K Hits the sync proof Adv shows;
// K comes to read S before Adv's answer arrives. The member found then is at K's class then.
#[test]
fn an_answer_after_the_testers_class_moved_opens_nothing_at_the_old_class() {
    let s0 = StepKeys::new(1, 0);
    for moved in [false, true] {
        let (mut k, mut adv) = store_dialed_by_adv(&s0, [2; 32]);
        adv.filter(&mut k, &[s0.proof], &K);
        let sent = k.sent();
        let Some(Msg::Offer { id, items }) = of_kind(&sent, 37).pop() else { panic!("K Hits the sync proof Adv shows") };
        assert!(matches!(items[..], [OfferItem::Hit { .. }]), "{items:?}");
        if moved {
            k.set(K, Some(reader(&s0, &[])));
            k.sent();
        }
        let tag = adv.tag_on(&s0.proof, &K);
        adv.send(&mut k, Msg::Shared { id, items: vec![osis_proto::SharedItem { code: Code::OK, tag: Some(tag), sig: None, level: osis_proto::Level::Sync }], at: None });
        adv.find(&mut k, K.tid, SourceClass::Store);
        let own = k.opens.members(adv.peer).get(&K).map(|m| m.own);
        // a class is declared at finding, whichever Hit opened P: the class now
        let want = if moved { SourceClass::Reader } else { SourceClass::Store };
        assert_eq!(own, Some(want), "moved {moved}");
    }
}

/// The entries of S node `at` holds.
fn held_of(w: &crate::harness::World, at: usize, s: &Unit) -> std::collections::BTreeSet<osis_base::BlobId> {
    w.store(at).entries(s).unwrap().into_iter().map(|e| e.blob).collect()
}

/// Node 0 writes thing `t` a new value; the entries of S it logged for it.
fn write_value(w: &mut crate::harness::World, t: osis_base::Tid, s: &Unit, v: i64) -> std::collections::BTreeSet<osis_base::BlobId> {
    let before = held_of(w, 0, s);
    w.write(0, |e| {
        let mut m = osis_engine::Mutation::new();
        m.set(t, &crate::harness::history::value_ak(), &osis_base::Value::Int(v)).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    w.advance(10);
    held_of(w, 0, s).difference(&before).copied().collect()
}

/// Nodes 1 and 2 meet again (node 0 still away from node 2); whether node 2 held any of `blobs`
/// after any delivery until 30 s after they meet (it may drop S's entries later, once it learns
/// it no longer holds S).
fn served_at_reconnect(w: &mut crate::harness::World, s: &Unit, blobs: &std::collections::BTreeSet<osis_base::BlobId>) -> bool {
    w.rejoin(1, 2);
    let (mut served, mut met) = (false, None);
    let start = w.now().0;
    while met.is_none_or(|t| w.now().0 < t + 30_000) && w.now().0 < start + 3_600_000 && w.step_or_wake() {
        served |= !held_of(w, 2, s).is_disjoint(blobs);
        if met.is_none() && w.links_of(1).iter().any(|(_, j)| *j == 2) {
            met = Some(w.now().0);
        }
    }
    assert!(met.is_some(), "they met again");
    served
}

/// Node 0 removes node 2's account from t.
fn removed(w: &mut crate::harness::World, _: osis_base::Tid) {
    let _ = crate::harness::play(w, &[crate::harness::Step::Remove(0, 0, crate::harness::history::Holder::Node(2))], String::new());
    w.run();
}

// spec/sync-opens.md §6, spec/sync-set.md §2 Kept units: D is minted with actor M and given no
// grant, so M's open covers it and its bodies go under M's kept unit. Node 2 reads M; node 1 keeps
// M unread. Node 2 is removed from M while away and node 0 writes D; meeting node 1, node 2 is
// served nothing written after (without the removal it is served the write).
#[test]
fn a_removal_from_the_mint_admin_while_away_serves_nothing_after_it() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Holder, world_of};
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    let _ = crate::harness::play(&mut w, &[New(0), Rotate(0, 0), NewIn(0, 0), Grant(0, 0, 1, Gives::Syncs), Grant(0, 0, 2, Gives::Reads), Run], String::new());
    assert_eq!(w.history.things.len(), 2, "D minted with M");
    let (m, d) = (w.history.things[0].0, w.history.things[1].0);
    let s = Unit::kept(m);
    write_value(&mut w, d, &s, 1);
    w.run();
    assert_eq!(w.engine(2).get(&d, &crate::harness::history::value_ak()).ok().flatten(), Some(osis_base::Value::Int(1)), "node 2 reads D");
    w.partition(0, 2);
    w.partition(1, 2);
    let _ = crate::harness::play(&mut w, &[Remove(0, 0, Holder::Node(2))], String::new());
    w.run();
    let after = write_value(&mut w, d, &s, 2);
    w.run();
    assert!(!after.is_empty() && after.is_subset(&held_of(&w, 1, &s)), "node 1 took the write");
    let a2 = w.node(2).account.unwrap();
    assert!(w.engine(2).roster(&m).contains_key(&a2), "node 2 has not heard of its removal");
    assert!(!served_at_reconnect(&mut w, &s, &after), "nothing written after the removal");
    assert!(!w.engine(2).roster(&m).contains_key(&a2), "node 2 took its removal");
}

// spec/sync-opens.md §4 Admissible (shows: each held read epoch's read proof), §6 (outdated: served
// only the superseding entries of its credential's epoch): node 2 reads t from node 0 alone and never met node 1. Node
// 0 removes node 2 and writes while node 2 is away; node 1 takes both. Meeting node 1 for the
// first time, node 2 opens t by its older read proof (node 1 shows it): it takes its removal and
// is served nothing written after, though node 1's log moved past the rotation before the open.
#[test]
fn a_removed_reader_meeting_a_reader_first_takes_its_removal_alone() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, world_of};
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    w.partition(1, 2);
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Grant(0, 0, 2, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    let s = Unit::thing(t);
    let before = write_value(&mut w, t, &s, 1);
    w.advance(1000);
    assert!(!before.is_empty() && before.is_subset(&held_of(&w, 2, &s)), "node 2 reads t");
    w.partition(0, 2);
    removed(&mut w, t);
    let after = write_value(&mut w, t, &s, 2);
    w.run();
    assert!(after.is_subset(&held_of(&w, 1, &s)), "node 1 took the write");
    let a2 = w.node(2).account.unwrap();
    assert!(w.engine(2).roster(&t).contains_key(&a2), "node 2 has not heard of its removal");
    assert!(!served_at_reconnect(&mut w, &s, &after), "nothing written after the removal");
    assert!(!w.engine(2).roster(&t).contains_key(&a2), "node 2 took its removal");
}

// spec/sync-opens.md §3 (records), notes/sync-opens.md (One connection, one record per pair): a record no connection holds
// stays in memory only while it has a member: a dialer proving a fresh account each time, with no
// role on S, leaves nothing in memory once gone; a reader of S, its record with its member.
#[test]
fn a_record_with_no_member_leaves_memory_with_its_connection() {
    let mut p = readers();
    p.close();
    p.a.settle();
    assert_eq!(p.a.opens.records_in_memory(), 1, "the reader's record, with its member");
    // the dialer holds nothing of S from here
    p.b.set(S, None);
    for n in 0..10u8 {
        p.connect(2 + u64::from(n), account(1), account(100 + n));
        p.run();
        assert!(!p.a.open(p.ca, &S), "no role on S");
        p.close();
        p.a.settle();
    }
    assert_eq!(p.a.opens.records_in_memory(), 1, "the strangers' records left memory");
}


/// The claim key the claim tests use.
fn claim_key() -> osis_crypto::SigningSecret {
    osis_crypto::SigningSecret::from_seed(&osis_crypto::Secret32::from_bytes([3; 32]))
}

/// A grantee testing `claim_key()` at `at` (`claimant`) and a store at `head` showing it as a head
/// claim key (`store_claiming`), run.
fn claim_pair(at: &StepKeys, head: &StepKeys) -> (Pair, osis_crypto::SigningSecret) {
    let claim = claim_key();
    let mut g = Side::new(1);
    let mut k = Side::new(2);
    g.table.set(K, Some(claimant(at, &claim)));
    k.table.set(K, Some(store_claiming(head, &[claim.verifying_key().to_bytes()])));
    let mut p = Pair::new(g, k, Proven::default(), Proven::default());
    p.run();
    (p, claim)
}

/// A store of S at head `head` showing `claims` as its head claim keys (spec/sync-store.md §3 Bound).
fn store_claiming(head: &StepKeys, claims: &[[u8; 32]]) -> osis_sync::opens::holds::Creds {
    let mut c = store(head);
    c.shows.extend(claims.iter().map(|k| osis_sync::opens::cred::Shown::ClaimKey(*k)));
    c
}

/// A node holding no secret of S that tests `claim` at the store's head `head` (a grantee).
fn claimant(head: &StepKeys, claim: &osis_crypto::SigningSecret) -> osis_sync::opens::holds::Creds {
    osis_sync::opens::holds::Creds { holding: Some(osis_sync::types::Holding::Read), tests: vec![osis_sync::opens::cred::Tested::ClaimKey { key: Box::new(claim.clone()), sync: head.pk(), holder: None }], ..Default::default() }
}

// spec/sync-opens.md §5 (Filter: a whole generation shows no change, the additions for what
// changed follow it): a store whose copy of a claim's proof went (it stopped following K and
// follows it again) owes the claimant an addition showing the claim key, which alone makes the
// claimant Hit again. Where that generation is a whole one, its acknowledgement passes nothing:
// the additions after it, lost with the connection, go again on the next (failed while the
// whole one's acknowledgement let `acked_pos` pass the change: the claimant's open one-sided
// for good).
#[test]
fn additions_owed_after_a_whole_generation_outlive_its_connection() {
    let s0 = StepKeys::new(1, 0);
    let claim = claim_key();
    let showing = || store_claiming(&s0, &[claim.verifying_key().to_bytes()]);
    let mut g = Side::new(1);
    let mut k = Side::new(2);
    g.table.set(K, Some(claimant(&s0, &claim)));
    k.table.set(K, Some(showing()));
    let mut p = Pair::new(g, k, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &K) && p.b.open(p.cb, &K), "opened by the claim both ways");
    p.b.set(K, None);
    p.run();
    // followed again beside more units than its filter has room to add: a whole generation
    p.b.table.set(K, Some(showing()));
    for i in 10..20 {
        p.b.table.set(Unit::kept(Tid::from_bytes([i; 15])), Some(store(&StepKeys::new(i, 0))));
    }
    p.b.settle();
    let mut whole = false;
    route_with(&mut p, |from_a, _, m| match &m {
        Msg::Beacons { base: None, .. } if !from_a => {
            whole = true;
            Some(m)
        }
        Msg::Beacons { .. } if !from_a => None,
        _ => Some(m),
    });
    assert!(whole, "a whole generation");
    assert!(!p.b.open(p.cb, &K), "the claimant's proof stands, the store's is gone");
    p.close();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &K) && p.b.open(p.cb, &K), "the claim shown anew is Hit again");
}

// spec/sync-opens.md §4 (One open rule) and §6 (the head moved past its sync key or past the one its claim was bound to): a claim
// key among the head claim keys opens S whole, proven by an open signature by it, its answer by
// the replier's head sync key; one no longer a head claim key is outdated, served up to its step's
// end. A grantee holding no secret of S opens a store by its claim key, whole on both sides; the
// store's head moves past the claim key's epoch and its member is
// outdated, not closed at once.
#[test]
fn a_claim_key_opens_whole_and_ends_at_a_head_move() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let (mut p, claim) = claim_pair(&s0, &s0);
    assert!(p.a.open(p.ca, &K) && p.b.open(p.cb, &K), "opened by the claim both ways");
    let at_store = p.b.opens.members(p.cb)[&K].clone();
    assert_eq!((at_store.by, at_store.outdated), (Some(Credential::ClaimKey(claim.verifying_key().to_bytes())), None), "whole");
    // the head moves: the claim is bound to an older step now
    p.b.set(K, Some(store_with(&s1, &[&s0])));
    assert!(p.b.opens.members(p.cb).get(&K).is_some_and(|m| m.outdated.is_some()), "outdated at its step's end");
}

// spec/sync-opens.md §4 One open rule (a head claim key): the grantee opened K by its claim key
// at the store's head; it then comes to read K at that head, so it tests proofs and no claim, but
// the head did not move: its open stays whole (failed while a claim open no longer tested was
// ended).
#[test]
fn a_claim_open_stays_whole_once_its_holder_holds_proofs() {
    let s0 = StepKeys::new(1, 0);
    let (mut p, claim) = claim_pair(&s0, &s0);
    assert!(p.a.open(p.ca, &K), "opened by the claim");
    p.a.set(K, Some(reader(&s0, &[])));
    let m = p.a.opens.members(p.ca)[&K].clone();
    assert_eq!((m.by, m.outdated), (Some(Credential::ClaimKey(claim.verifying_key().to_bytes())), None), "whole");
}

// spec/sync-opens.md §5 (Proof an answer carries: for a claim an open signature by the sync key of
// the replier's head): a claim's Hit answered by a store whose head sync key is not the one the
// claim was computed at opens nothing at the tester.
#[test]
fn a_claims_answer_signed_by_another_head_opens_nothing() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let (p, _) = claim_pair(&s0, &s1);
    assert!(!p.a.open(p.ca, &K), "the tester opens nothing on an answer by another head's key");
}

// spec/sync-store.md §6 Head: a node following S with no path asks Head; a node holding S answers
// with its path from its root, whatever the connection proved, and the asker takes the path.
#[test]
fn a_node_with_no_path_asks_head() {
    let st = StepKeys::new(1, 0);
    let claim = claim_key();
    let mut g = Side::new(1);
    let k = Side::new(2);
    g.table.set(S, Some(claimant(&st, &claim)));
    let mut p = Pair::new(g, k, Proven::default(), Proven::default());
    p.run();
    let heads = |p: &Pair| p.log.iter().filter(|(by_a, m)| *by_a && matches!(m, Msg::Head { unit_tid, .. } if *unit_tid == S.tid)).count();
    assert_eq!(heads(&p), 1, "asked Head once");
    let answered = p.log.iter().any(|(by_a, m)| !*by_a && matches!(m, Msg::Error { code: Code::UNKNOWN_UNIT, .. }));
    assert!(answered, "a node not holding S answers 13");
    p.run();
    assert_eq!(heads(&p), 1, "never again while S stands");
}

// spec/sync-opens.md §5 (Re-marking: a Head of S unanswered when its connection lets the record
// go), §1 (one connection per pair): a node with no path for S asks Head on a connection that
// loses the pair rule before the answer comes; the connection taking the record asks again.
#[test]
fn a_head_unanswered_on_a_released_connection_is_asked_again() {
    use osis_sync::types::ConnId;
    let st = StepKeys::new(1, 0);
    let claim = claim_key();
    let mut g = Side::new(1);
    let mut k = Side::new(2);
    g.table.set(S, Some(claimant(&st, &claim)));
    k.table.set(S, Some(reader(&st, &[])));
    let mut p = Pair::new(g, k, account(1), account(2));
    let is_head = |m: &Msg| matches!(m, Msg::Head { unit_tid, .. } if *unit_tid == S.tid);
    let mut lost = 0;
    route_with(&mut p, |by_a, _, m| {
        if by_a && is_head(&m) {
            lost += 1;
            return None;
        }
        Some(m)
    });
    assert_eq!(lost, 1, "asked Head, unanswered");
    // b dials a by a better route: the first connection lets the record go
    let (cb, ca) = (ConnId(2), ConnId(ConnId::ACCEPTED | 2));
    let (bb, ba) = binds_at([0x5c; 32], [0x6d; 32], [0x4a; 32], 0);
    p.b.pipe.binds.insert(cb, (bb, account(1)));
    p.a.pipe.binds.insert(ca, (ba, account(2)));
    p.a.take(ca, osis_sync::session::Incoming::Proved);
    p.b.take(cb, osis_sync::session::Incoming::Proved);
    let mut again = 0;
    route_with(&mut p, |by_a, c, m| {
        again += usize::from(by_a && c == ca && is_head(&m));
        Some(m)
    });
    assert!(p.a.opens.lost_to(p.ca) == Some(ca), "the first connection lost the pair rule");
    assert_eq!(again, 1, "Head asked again on the connection taking the record");
}

/// A holder with no credential of K has its record acknowledge K's position; a head heard then
/// gives it a claim key of K, its Hit lost with the connection, or (`blocked`) not yet tested
/// there while an Offer of another unit X goes unanswered. Whether the connection taking the
/// record opens K.
fn heard_claim_lost(blocked: bool) -> bool {
    use osis_sync::types::ConnId;
    let s0 = StepKeys::new(1, 0);
    let claim = claim_key();
    let mut g = Side::new(1);
    let mut k = Side::new(2);
    g.table.set(K, Some(osis_sync::opens::holds::Creds { holding: Some(osis_sync::types::Holding::Read), ..Default::default() }));
    k.table.set(K, Some(store_claiming(&s0, &[claim.verifying_key().to_bytes()])));
    let mut p = Pair::new(g, k, account(1), account(2));
    p.run();
    assert!(!p.a.open(p.ca, &K), "nothing opens K yet");
    let drop_offer = |p: &mut Pair| {
        let mut lost = 0;
        route_with(p, |by_a, _, m| {
            if by_a && lost == 0 && matches!(m, Msg::Offer { .. }) {
                lost += 1;
                return None;
            }
            Some(m)
        });
        assert_eq!(lost, 1, "an Offer went unanswered");
    };
    if blocked {
        let (st, x) = (StepKeys::new(2, 0), Unit::thing(Tid::from_bytes([0xa0; 15])));
        p.a.set(x, Some(reader(&st, &[])));
        p.b.set(x, Some(reader(&st, &[])));
        drop_offer(&mut p);
    }
    // a head heard: its claim key tested for this connection's life alone
    p.a.set(K, Some(osis_sync::opens::holds::Creds { heard: 1, ..claimant(&s0, &claim) }));
    if blocked {
        route_with(&mut p, |_, _, m| Some(m));
    } else {
        drop_offer(&mut p);
    }
    let (cb, ca) = (ConnId(2), ConnId(ConnId::ACCEPTED | 2));
    let (bb, ba) = binds_at([0x5c; 32], [0x6d; 32], [0x4a; 32], 0);
    p.b.pipe.binds.insert(cb, (bb, account(1)));
    p.a.pipe.binds.insert(ca, (ba, account(2)));
    p.a.take(ca, osis_sync::session::Incoming::Proved);
    p.b.take(cb, osis_sync::session::Incoming::Proved);
    route_with(&mut p, |_, _, m| Some(m));
    assert!(p.a.opens.lost_to(p.ca) == Some(ca), "the first connection lost the pair rule");
    p.a.open(ca, &K)
}

// spec/sync-opens.md §5 (Testing; Re-marking: a Hit unanswered when its connection lets the
// record go), §3 (`changed_at`: claim keys of heads Head answers gave alone do not advance it): a
// claim key of a heard head Hits K past the record's `acked_pos`, lost with the connection; the
// connection taking the record tests K again and opens it (failed: K was never tested again).
#[test]
fn a_hit_unanswered_on_a_released_connection_is_tried_again() {
    assert!(heard_claim_lost(false), "K opened on the connection taking the record");
}

// spec/sync-opens.md §5 (Testing; Re-marking: a test due when its connection lets the record go):
// as above, but K's test waits behind an unanswered Offer of another unit when the connection goes
// (failed: K was never tested again).
#[test]
fn a_test_due_on_a_released_connection_is_made_again() {
    assert!(heard_claim_lost(true), "K opened on the connection taking the record");
}

/// A claimant waiting at step 0 of S (its claim keys there, none shown) beside `n` units it
/// shares with a reader at one step, which answers it Head of S or not (`answered`); the reader's head of S then moves
/// past step 0. Returns the Head asks of S before and after the move, the units the claimant
/// tested for the move, and the HeadMoveds the reader sent.
fn waiting_claimant(n: u8, answered: bool) -> (usize, usize, u64, usize) {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let claim = claim_key();
    let mut g = Side::new(1);
    let mut k = Side::new(2);
    g.table.set(S, Some(claimant(&s0, &claim)));
    k.table.set(S, Some(reader(&s0, &[])));
    if answered {
        k.table.heads_answered.insert(S);
    }
    for i in 0..n {
        let (st, id) = (StepKeys::new(2, i), Unit::thing(Tid::from_bytes([0xa0, i, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        g.table.set(id, Some(reader(&st, &[])));
        k.table.set(id, Some(reader(&st, &[])));
    }
    let mut p = Pair::new(g, k, Proven::default(), Proven::default());
    p.run();
    let heads = |p: &Pair| p.log.iter().filter(|(by_a, m)| *by_a && matches!(m, Msg::Head { unit_tid, .. } if *unit_tid == S.tid)).count();
    let before = heads(&p);
    let tested = p.a.opens.work().tested;
    p.b.table.set(S, Some(reader(&s1, std::slice::from_ref(&s0))));
    p.settle();
    let told = p.log.iter().filter(|(by_a, m)| !*by_a && matches!(m, Msg::HeadMoved { unit_tid } if *unit_tid == S.tid)).count();
    (before, heads(&p), p.a.opens.work().tested - tested, told)
}

// spec/sync-opens.md §5 (HeadMoved): a holder testing claim keys at a step the peer's head has
// moved past hears of the move by the peer's HeadMoved, so it asks Head again though nothing it
// holds changed.
#[test]
fn a_waiting_claimant_asks_head_again_once_the_peers_head_moves() {
    let (before, after, _, told) = waiting_claimant(0, true);
    assert_eq!(before, 1, "asked Head once while S stands");
    assert_eq!(told, 1, "told of the move");
    assert_eq!(after, 2, "asked again once the peer's head moved");
}

// spec/sync-opens.md §5 (HeadMoved), §4 (What a request is answered): a HeadMoved goes only to a
// peer answered Head of S, never to one whose Head is answered as for an unknown unit.
#[test]
fn a_head_moved_goes_only_where_head_is_answered() {
    for (answered, told) in [(true, 1), (false, 0)] {
        let (before, _, _, sent) = waiting_claimant(0, answered);
        assert_eq!((before, sent), (1, told), "answered Head: {answered}");
    }
}

// spec/sync-opens.md §5 (HeadMoved): the move is found by the HeadMoved alone: the claimant tests
// the one unit it names and asks one Head, at n and 10n units shared.
#[test]
fn a_head_moved_tests_what_moved_alone_at_n_and_10n() {
    let small = waiting_claimant(10, true);
    let large = waiting_claimant(100, true);
    assert_eq!((small.1 - small.0, large.1 - large.0), (1, 1), "one Head asked for the move");
    assert_eq!(small.2, large.2, "the units tested for the move do not grow with those shared");
    assert!(small.2 <= 2, "tested {}", small.2);
}

/// A reader of S at step 0 and its only peer, a reader at step 1 holding no secret of step 0
/// that answers it Head of S (the reader's proven role): nothing either shows is tested by the
/// other, so no open stands. Met and run: the peer told the reader its head (HeadMoved, at the
/// take).
fn behind_pair() -> Pair {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut b = Side::new(1);
    let mut k = Side::new(2);
    b.table.set(S, Some(reader(&s0, &[])));
    k.table.set(S, Some(reader(&s1, &[])));
    k.table.heads_answered.insert(S);
    Pair::new(b, k, account(1), account(2))
}

fn is_head(m: &Msg) -> bool {
    matches!(m, Msg::Head { unit_tid, .. } if *unit_tid == S.tid)
}

/// Routes `p` through `f`, the peer's answer to each Head of S made a head (the scripted store
/// registers none, so it answers 13). Returns the Heads `a` asked that reached the peer.
fn route_heads(p: &mut Pair, mut f: impl FnMut(bool, &Msg) -> bool) -> usize {
    let mut asked = BTreeSet::new();
    let mut n = 0;
    route_with(p, |by_a, _, m| {
        if !f(by_a, &m) {
            return None;
        }
        match m {
            Msg::Head { id, .. } if by_a && is_head(&m) => {
                asked.insert(id);
                n += 1;
                Some(m)
            }
            Msg::Error { id, .. } if !by_a && asked.remove(&id) => Some(Msg::HeadReply { id, head: osis_blob::WireHead { sync: vec![(StepKeys::new(1, 1).sync.verifying_key(), Vec::new())], write: Vec::new() } }),
            m => Some(m),
        }
    });
    n
}

/// `a` reads `n` units behind `b`'s head of each, which `b` answers Head of; their routes run,
/// every Head answered: the heads heard judged, and the units whose heads `a` heard.
fn heads_heard_of(n: u8) -> (u64, usize) {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    for i in 0..n {
        a.table.set(sid(i), Some(reader(&s0, &[])));
        b.table.set(sid(i), Some(reader(&s1, &[])));
        b.table.heads_answered.insert(sid(i));
    }
    let mut p = Pair::new(a, b, account(1), account(2));
    osis_base::costs::take();
    let mut asked = BTreeSet::new();
    route_with(&mut p, |by_a, _, m| match m {
        Msg::Head { id, .. } if by_a => {
            asked.insert(id);
            Some(m)
        }
        Msg::Error { id, .. } if !by_a && asked.remove(&id) => Some(Msg::HeadReply { id, head: osis_blob::WireHead { sync: vec![(s1.sync.verifying_key(), Vec::new())], write: Vec::new() } }),
        m => Some(m),
    });
    let judged = osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "opens: heads heard judged").map(|(.., n)| n).sum();
    (judged, p.a.table.heard.values().filter(|h| !h.is_empty()).count())
}

// spec/sync-opens.md §5 (Testing; the heads heard handed to the engine, `Engine::hear_heads`): a
// Head answer judges the heads heard of its own point alone: as many judgements per head heard at
// n and 10n points.
#[test]
fn a_head_heard_judges_its_own_point_alone() {
    let ((small, a), (large, b)) = (heads_heard_of(5), heads_heard_of(50));
    assert_eq!((a, b), (5, 50), "every head heard");
    assert!(small > 0 && large == 10 * small, "{small} judged at n, {large} at 10n");
}

// spec/sync-opens.md §5 (Testing: Head is owed while the record holds the peer's HeadMoved of P):
// a reader whose own secrets derive its head tests no claim key, and toward a peer holding none
// of its epochs holds no open; told the peer's head moved, it asks Head (failed: it never asked,
// and stayed behind until it met a holder of its epoch).
#[test]
fn a_holder_told_a_head_move_asks_head_with_no_open() {
    let mut p = behind_pair();
    let mut told = 0;
    let asked = route_heads(&mut p, |by_a, m| {
        told += usize::from(!by_a && matches!(m, Msg::HeadMoved { unit_tid } if *unit_tid == S.tid));
        true
    });
    assert!(!p.a.open(p.ca, &S), "nothing opens S");
    assert_eq!(told, 1, "told the peer's head");
    assert_eq!(asked, 1, "asked Head once");
    assert_eq!(p.a.table.heard.get(&S).map(Vec::len), Some(1), "heard the peer's head");
    // asked and tested at: the record holds the move no more
    p.close();
    p.connect(2, account(1), account(2));
    assert_eq!(route_heads(&mut p, |_, _| true), 0, "not asked again at the next take");
}

// spec/sync-opens.md §5 (HeadMoved: the record holds the peer's head move until asked and tested
// at): the Head asked after a HeadMoved is lost with its connection, and the node restarts; the
// record's next connection asks again (failed while the move was the connection's: nothing of
// the reader's own moved, and the peer's `acked_pos` was past its move).
#[test]
fn a_head_move_told_is_owed_a_head_across_a_lost_connection() {
    let mut p = behind_pair();
    let mut lost = 0;
    route_heads(&mut p, |by_a, m| {
        lost += usize::from(by_a && is_head(m));
        !(by_a && is_head(m))
    });
    assert_eq!(lost, 1, "asked Head, unanswered");
    p.close();
    p.a.restart();
    p.connect(2, account(1), account(2));
    assert_eq!(route_heads(&mut p, |_, _| true), 1, "asked again on the record's next connection");
    assert_eq!(p.a.table.heard.get(&S).map(Vec::len), Some(1), "heard the peer's head");
}

// spec/sync-opens.md §5 (HeadMoved: ... until asked and tested at): the head a Head answer gave
// is the connection's, so one lost before its claim key was Hit is asked again: the reader's
// Head is answered, the Offer by the claim key computed at that head is lost with the
// connection, and the next connection asks Head and Hits again (failed while the move left the
// record at the answer).
#[test]
fn a_head_heard_and_lost_before_its_test_is_asked_again() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let claim = claim_key();
    let mut p = behind_pair();
    let mut showing = reader(&s1, &[]);
    showing.shows.push(osis_sync::opens::cred::Shown::ClaimKey(claim.verifying_key().to_bytes()));
    p.b.set(S, Some(showing));
    let mut with = reader(&s0, &[]);
    with.tests.push(osis_sync::opens::cred::Tested::ClaimKey { key: Box::new(claim.clone()), sync: s1.pk(), holder: None });
    with.heard = 1;
    p.a.table.heard_as(S, with, reader(&s0, &[]));
    let is_offer = |m: &Msg| matches!(m, Msg::Offer { items, .. } if items.iter().any(|i| matches!(i, OfferItem::Hit { sig: Some(_), .. })));
    let mut lost = 0;
    route_heads(&mut p, |by_a, m| {
        lost += usize::from(by_a && is_offer(m));
        !(by_a && is_offer(m))
    });
    assert_eq!(lost, 1, "the claim key at the heard head Hit, unanswered");
    p.close();
    p.a.settle();
    assert_eq!(p.a.table.heard.get(&S).map(Vec::len), Some(0), "the head heard went with its connection");
    p.connect(2, account(1), account(2));
    let mut hits = 0;
    let heads = route_heads(&mut p, |by_a, m| {
        hits += usize::from(by_a && is_offer(m));
        true
    });
    assert_eq!((heads, hits), (1, 1), "Head asked and the claim key Hit again");
}

/// A thing node `i` mints with its account as admin and holds, its value `v`.
fn minted(w: &mut crate::harness::World, i: usize, v: i64) -> osis_base::Tid {
    use osis_crdt::{Op, PathOp};
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = osis_engine::Mutation::new();
        let t = m.create(e.thing_record(d, None));
        m.set(t, &crate::harness::history::value_ak(), &osis_base::Value::Int(v)).unwrap();
        m.op(d, &osis_schema::core_types::HOLDS, PathOp { path: vec![], op: Op::Add(osis_base::Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    })
}

/// Node `i` holds `t` by a strong from its account.
fn holds(w: &mut crate::harness::World, i: usize, t: osis_base::Tid) {
    use osis_crdt::{Op, PathOp};
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = osis_engine::Mutation::new();
        m.op(d, &osis_schema::core_types::HOLDS, PathOp { path: vec![], op: Op::Add(osis_base::Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
    });
}

/// Node `i` removes `holder`'s grant on `t`.
fn remove(w: &mut crate::harness::World, i: usize, t: osis_base::Tid, holder: osis_base::Tid) {
    w.write(i, |e| e.lower(&t, &osis_engine::flows::Lowering { holder, new: None, retain: None })).unwrap();
}

// spec/sync-judgement.md §6 (Stops: a claim giving it its head's sync secret keeps S again):
// Alice grants Bob sync on T, which he keeps in a blind store, removes him (his store stops at a head past
// its keys), then grants him read: only the grant's claim, bound to that head, lets him in, and
// Bob reads T.
#[test]
fn a_stopped_store_granted_again_reads() {
    use crate::harness::{grant};
    use osis_base::Role;
    let mut w = crate::harness::contacts();
    w.expect_lost(1);
    let bob = w.node(1).account.unwrap();
    let t = minted(&mut w, 0, 7);
    w.told(0, t, bob, &grant(Role::Sync)).unwrap();
    holds(&mut w, 1, t);
    w.run();
    let s = Unit::kept(t);
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(osis_engine::sync::Holding::Unread));
    assert!(!w.store(1).entries(&s).unwrap().is_empty(), "Bob keeps S");
    remove(&mut w, 0, t, bob);
    w.run();
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "Bob's store stopped");
    w.told(0, t, bob, &grant(Role::Read)).unwrap();
    w.run();
    assert_eq!(w.engine(1).get(&t, &crate::harness::history::value_ak()).unwrap(), Some(osis_base::Value::Int(7)), "Bob reads T");
}

// ---- finding units within one open (spec/sync-opens.md §4 Finding units) ----

/// The sharing point every unit of the finding tests is covered by.
const P: Tid = Tid::from_bytes([0xee; 15]);

/// Thing unit `i` of the finding tests.
fn nth(i: u32) -> Unit {
    let mut b = [0; 15];
    b[..4].copy_from_slice(&i.to_be_bytes());
    Unit::thing(Tid::from_bytes(b))
}

/// `side` reads P (one credential) and holds units `range` read, P covering each.
fn holds_under_p(side: &mut Side, range: std::ops::Range<u32>) {
    side.table.set_point(P, Some(reader(&StepKeys::new(7, 0), &[])));
    for i in range {
        side.table.set_unit(nth(i), Some((osis_sync::types::Holding::Read, &[(P, osis_base::Role::Read)])));
    }
}

/// Units named within opens in `log` (lists and names, both ways).
fn units_named(log: &[(bool, Msg)]) -> usize {
    log.iter().map(|(_, m)| match m {
        Msg::Units { kind: osis_proto::UnitsKind::List | osis_proto::UnitsKind::Name, units, .. } => units.len(),
        _ => 0,
    }).sum()
}

/// `a` holds `n` units under P, `b` the first `m` of them; they meet. The units named, and
/// the pair.
fn first_contact(n: u32, m: u32) -> (usize, Pair) {
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..n);
    holds_under_p(&mut b, 0..m);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert!((0..m).all(|i| p.a.open(p.ca, &nth(i)) && p.b.open(p.cb, &nth(i))), "the shared units are found");
    assert_eq!(p.a.opens.members(p.ca).len(), m as usize, "and no other");
    (units_named(&p.log), p)
}

// spec/sync-opens.md §4 (Listing; Cost): at first contact the side naming fewer lists: the units
// named are the smaller side's, the same at n and 10n units on the other.
#[test]
fn first_contact_names_the_smaller_set() {
    let (small, _) = first_contact(100, 10);
    let (large, _) = first_contact(1000, 10);
    assert_eq!((small, large), (10, 10));
}

// spec/sync-streams.md §1 (Stall: the peer owes its list of a round it lists): each page of a
// long list, within the peer's size, is an answer, so a list longer than the stall clock's byte
// bound for other frames still moves it page by page; the list's end ends what is owed. Fails
// with only the list's end counting (an honest lister of many units on a slow link is closed
// mid-list, and lists again from the start at the next connection).
#[test]
fn each_page_of_a_list_owed_is_an_answer() {
    let n = osis_proto::limits::MAX_UNITS as u32 + 1;
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..n + 1);
    holds_under_p(&mut b, 0..n);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    let mut owed = Vec::new();
    loop {
        let (fa, fb) = (p.a.sent(), p.b.sent());
        if fa.is_empty() && fb.is_empty() {
            break;
        }
        for (_, m) in fa {
            p.b.take(p.cb, incoming(m));
        }
        for (_, m) in fb {
            let list = matches!(m, Msg::Units { kind: osis_proto::UnitsKind::List, .. });
            if list && owed.is_empty() {
                owed.push(p.a.opens.owed(p.ca));
            }
            p.a.take(p.ca, incoming(m));
            if list {
                owed.push(p.a.opens.owed(p.ca));
            }
        }
    }
    assert!(matches!(owed[..], [Some(before), Some(first), None] if before != first), "b lists in two pages, the first an answer, the last ending what is owed: {owed:?}");
}

/// Two sides holding `n` units under P met and parted; then `a` comes to hold `k` more units,
/// `b` too, and `b` drops none. The units named and the units listed at the reconnect.
fn reconnect_after(n: u32, k: u32) -> (usize, u64) {
    let (_, mut p) = first_contact(n, n);
    p.close();
    holds_under_p(&mut p.a, n..n + k);
    holds_under_p(&mut p.b, n..n + k);
    p.a.settle();
    p.b.settle();
    p.log.clear();
    osis_base::costs::take();
    p.connect(2, account(1), account(2));
    p.run();
    let listed = osis_base::costs::take().iter().filter(|(c, ..)| *c == "opens: units listed").map(|(.., x)| *x).sum();
    assert!((0..n + k).all(|i| p.a.open(p.ca, &nth(i)) && p.b.open(p.cb, &nth(i))), "every unit shared");
    (units_named(&p.log), listed)
}

// spec/sync-opens.md §4 (Held-set log; Changes; Cost): a reconnect names the changes since the
// pair last met, from the held-set log past each side's found position, and lists nothing: the
// same at n and 10n units held. Fails if a reconnect lists the open again.
#[test]
fn a_reconnect_names_only_the_changes_since() {
    let (named, listed) = reconnect_after(100, 5);
    assert_eq!(reconnect_after(1000, 5), (named, listed));
    assert_eq!((named, listed), (10, 0), "each side names its 5 changes");
}

// spec/sync-set.md §3 (To be waited for: on a connection up, a naming of S within an open there
// unanswered): `a` comes to hold units under P while connected to `b`, which holds none of them:
// `a` waits on each for `b` while `b` leaves the naming unanswered, for no peer the rosters do not
// name, and for none while the connection is down; the reconnect names them again and `b`'s
// answer ends every wait.
#[test]
fn a_naming_unanswered_on_a_connection_is_waited_for() {
    let (_, mut p) = first_contact(3, 3);
    holds_under_p(&mut p.a, 3..53);
    p.a.settle();
    let wait = |p: &Pair, f: fn(Option<osis_sync::types::ConnId>, &osis_store::Named) -> Peer| (3..53).filter(|i| p.a.opens.wait_for(&p.a.store, &nth(*i), f).unwrap()).count();
    let may: fn(_, &_) -> Peer = |_, _| Peer::MayHold;
    // `b` reads every naming and its answers are lost
    for _ in 0..4 {
        for (c, m) in p.a.sent() {
            if c == p.ca {
                p.b.take(p.cb, incoming(m));
            }
        }
        p.b.sent();
    }
    assert_eq!(wait(&p, may), 50, "b has not answered");
    assert_eq!(wait(&p, |_, _| Peer::Unlisted), 0, "a peer the rosters do not name");
    p.close();
    assert_eq!(wait(&p, may), 0, "b away: nothing waits for a peer not connected");
    p.connect(2, account(1), account(2));
    p.run();
    assert_eq!(wait(&p, may), 0, "b answered: it holds none of them");
}

// spec/sync-opens.md §4 (Held-set log: a naming ended while no connection holds the record lists
// that open again; Listing): `b` stops syncing one of the units it shared with `a` while they
// are apart, so P is listed at the reconnect; the listing leaves `a` the other units alone, and
// the next
// reconnect agrees. Fails with a listing that keeps members it did not find (`a` keeps the unit,
// serves it to no one, and the two records list again at every meeting).
#[test]
fn a_listing_leaves_what_it_does_not_find() {
    let (_, mut p) = first_contact(3, 3);
    p.close();
    p.b.table.set_unit(nth(0), None);
    p.b.settle();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(!p.a.open(p.ca, &nth(0)), "a no longer shares the unit b dropped");
    assert!((1..3).all(|i| p.a.open(p.ca, &nth(i)) && p.b.open(p.cb, &nth(i))), "the rest stay shared");
    p.close();
    p.log.clear();
    p.connect(3, account(1), account(2));
    p.run();
    assert!(!p.log.iter().any(|(_, m)| matches!(m, Msg::Units { .. })), "nothing left to state: {:?}", p.log);
}

// spec/sync-opens.md §4 (Listing), §3 (Statements: a side's naming as it is when stated): `a`,
// naming fewer, sizes its round with two units and stops syncing one before `b`'s size arrives;
// its list names only the unit it still syncs, so the two shared sets agree. Fails with a list
// kept from the size: `a` states the unit it dropped, `b` shares it alone, and its joins of it
// are answered as for a unit not shared until the connection stalls.
#[test]
fn a_list_names_what_is_named_when_it_is_sent() {
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..2);
    holds_under_p(&mut b, 0..3);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    let (mut dropped, mut listed) = (false, Vec::new());
    loop {
        let (fa, fb) = (p.a.sent(), p.b.sent());
        if fa.is_empty() && fb.is_empty() {
            break;
        }
        for (_, m) in fa {
            if let Msg::Units { kind: osis_proto::UnitsKind::List, units, .. } = &m {
                listed.extend(units.iter().map(|(n, _)| *n));
            }
            p.b.take(p.cb, incoming(m));
        }
        for (_, m) in fb {
            if !dropped && matches!(m, Msg::Units { kind: osis_proto::UnitsKind::Size, .. }) {
                dropped = true;
                p.a.table.set_unit(nth(0), None);
                p.a.settle();
            }
            p.a.take(p.ca, incoming(m));
        }
    }
    assert!(dropped, "b sized the round");
    assert_eq!(listed, vec![nth(1).name()], "a lists what it names as it lists");
    assert!(p.a.open(p.ca, &nth(1)) && p.b.open(p.cb, &nth(1)), "the unit both sync is shared");
    assert!(!p.b.open(p.cb, &nth(0)), "b shares nothing a stopped syncing");
}

/// `a` and `b` met sharing units 0 and 1 under P, `b` holding unit 2 too; `a` comes to hold
/// unit 2 and names it, and `b` took the page: its answer is in `b`'s pipe, unread.
fn named_and_unanswered() -> Pair {
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..2);
    holds_under_p(&mut b, 0..3);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    p.a.table.set_unit(nth(2), Some((osis_sync::types::Holding::Read, &[(P, osis_base::Role::Read)])));
    p.a.settle();
    for (_, m) in p.a.sent() {
        p.b.take(p.cb, incoming(m));
    }
    assert!(p.b.open(p.cb, &nth(2)), "b holds a's statement and names the unit: shared at b");
    p
}

// spec/sync-opens.md §3 (Statements: a unit statement unanswered is owed as it is now): `a` names
// a unit and stops syncing it before `b`'s answer is read; it states it gone, though its record
// holds no statement of `b`'s naming it. Fails with gone stated only where the peer is known to
// name the unit: `b` shares it alone.
#[test]
fn a_unit_named_and_dropped_before_its_answer_is_stated_gone() {
    let mut p = named_and_unanswered();
    p.a.table.set_unit(nth(2), None);
    p.a.settle();
    p.run();
    assert!(!p.b.open(p.cb, &nth(2)) && !p.a.open(p.ca, &nth(2)), "neither shares what a dropped");
    assert!((0..2).all(|i| p.a.open(p.ca, &nth(i)) && p.b.open(p.cb, &nth(i))), "the rest stay shared");
}

// spec/sync-opens.md §3 (Statements: a unit statement unanswered is owed as it is now): the
// answer to `a`'s page naming a unit is lost with the connection, and `a` stops syncing the unit
// while apart: the held-set log holds no entry of it, yet the next connection states it gone.
// Fails with unit statements owed by the log alone: `b` keeps `a`'s statement and shares the
// unit alone at every later connection.
#[test]
fn a_unit_named_its_answer_lost_then_dropped_is_stated_gone() {
    let mut p = named_and_unanswered();
    p.close();
    p.a.restart();
    p.a.table.set_unit(nth(2), None);
    p.a.settle();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(!p.b.open(p.cb, &nth(2)) && !p.a.open(p.ca, &nth(2)), "neither shares what a dropped");
    assert!((0..2).all(|i| p.a.open(p.ca, &nth(i)) && p.b.open(p.cb, &nth(i))), "the rest stay shared");
    p.close();
    p.log.clear();
    p.connect(3, account(1), account(2));
    p.run();
    assert!(!p.log.iter().any(|(_, m)| matches!(m, Msg::Units { .. })), "nothing left to state: {:?}", p.log);
}

// spec/sync-opens.md §3 (Statements: until the answer to the latest statement of the unit is
// read): `a` names a unit, then states it gone, both pages out; the first page's answer is read
// and the connection lost before the second reaches `b`. The next connection states it gone.
// Fails with the first answer ending what is owed: `b` shares the unit alone.
#[test]
fn a_unit_stated_twice_is_owed_until_its_latest_answer() {
    let mut p = named_and_unanswered();
    p.a.table.set_unit(nth(2), None);
    p.a.settle();
    for (_, m) in p.b.sent() {
        p.a.take(p.ca, incoming(m));
    }
    p.close();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(!p.b.open(p.cb, &nth(2)), "b shares nothing a stopped syncing");
}

/// `a` (units 0 and 1 under P) and `b` (units 0 to 2) meet and `a`, naming fewer, lists: its
/// list is taken by `b`, whose answers are in its pipe, unread.
fn listed_and_unanswered() -> Pair {
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..2);
    holds_under_p(&mut b, 0..3);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    loop {
        let fa = p.a.sent();
        let listed = fa.iter().any(|(_, m)| matches!(m, Msg::Units { kind: osis_proto::UnitsKind::List, .. }));
        for (_, m) in fa {
            p.b.take(p.cb, incoming(m));
        }
        if listed {
            return p;
        }
        for (_, m) in p.b.sent() {
            p.a.take(p.ca, incoming(m));
        }
    }
}

// spec/sync-opens.md §3 (Statements: a unit statement unanswered is owed as it is now), §4
// (Listing): `a` lists a unit and stops syncing it before the list's answer is read: it states
// it gone after the list. Fails with gone stated only where the peer is known to name the unit:
// the round ends with `b` sharing it alone.
#[test]
fn a_unit_listed_and_dropped_before_its_answer_is_stated_gone() {
    let mut p = listed_and_unanswered();
    p.a.table.set_unit(nth(0), None);
    p.a.settle();
    p.run();
    assert!(!p.b.open(p.cb, &nth(0)) && !p.a.open(p.ca, &nth(0)), "neither shares what a dropped");
    assert!(p.a.open(p.ca, &nth(1)) && p.b.open(p.cb, &nth(1)), "the other stays shared");
}

// spec/sync-opens.md §3 (Statements: a unit statement unanswered is owed as it is now), §4
// (Listing): `a` names a unit while its round is under way, the round is found with that page
// still out, and the page's answer is lost with the connection; `a` stops syncing the unit while
// apart, and the next connection states it gone. Fails with only the pages sent within a found
// open owed: `b` shares the unit alone.
#[test]
fn a_page_out_as_its_round_is_found_is_owed_too() {
    let mut p = listed_and_unanswered();
    p.a.table.set_unit(nth(2), Some((osis_sync::types::Holding::Read, &[(P, osis_base::Role::Read)])));
    p.a.settle();
    for (_, m) in p.a.sent() {
        p.b.take(p.cb, incoming(m));
    }
    // every answer but the last, which answers the page naming unit 2
    let mut fb = p.b.sent();
    assert!(matches!(fb.pop(), Some((_, Msg::Units { kind: osis_proto::UnitsKind::Answer, units, .. })) if units.iter().any(|(n, _)| *n == nth(2).name())), "the page naming unit 2 is answered last");
    for (_, m) in fb {
        p.a.take(p.ca, incoming(m));
    }
    assert!(p.a.open(p.ca, &nth(1)), "a's round is found: it shares what it listed");
    p.close();
    p.a.table.set_unit(nth(2), None);
    p.a.settle();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(!p.b.open(p.cb, &nth(2)), "b shares nothing a stopped syncing");
    assert!((0..2).all(|i| p.a.open(p.ca, &nth(i)) && p.b.open(p.cb, &nth(i))), "the rest stay shared");
}

// spec/sync-opens.md §3 (Statements: a unit statement unanswered is owed as it is now): `a`'s
// page stating a unit gone is lost with the connection; the next one states it again. Fails with
// the statement dropped as it goes: `b` shares the unit alone.
#[test]
fn a_unit_stated_gone_on_a_lost_page_is_stated_gone_again() {
    let (_, mut p) = first_contact(3, 3);
    p.a.table.set_unit(nth(0), None);
    p.a.settle();
    p.close();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(!p.b.open(p.cb, &nth(0)), "b shares nothing a stopped syncing");
    assert!((1..3).all(|i| p.a.open(p.ca, &nth(i)) && p.b.open(p.cb, &nth(i))), "the rest stay shared");
}

// spec/sync-opens.md §4 (Held-set log), §3 (Record: what a record keeps): the log and the found
// positions outlast a restart: a reconnect after one names nothing and lists nothing.
#[test]
fn the_held_set_log_outlasts_a_restart() {
    let (_, mut p) = first_contact(50, 50);
    p.close();
    p.a.restart();
    p.b.restart();
    p.log.clear();
    p.connect(2, account(1), account(2));
    p.run();
    assert_eq!(units_named(&p.log), 0);
    assert!((0..50).all(|i| p.a.open(p.ca, &nth(i))));
}

// spec/sync-opens.md §4 (Wanted): what a peer found of a wanted thing outlasts a restart: `a`
// wants unit 5's thing, which `b` reads under P, and is told it found within P; restarted with no
// connection, `a` follows it again by the chain found; wanted no more at the next restart, it is
// found no more.
#[test]
fn what_was_found_outlasts_a_restart() {
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..1);
    holds_under_p(&mut b, 0..10);
    let t = nth(5).tid;
    a.table.wanted.insert(t);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert_eq!(p.a.table.found.get(&t), Some(&vec![P]), "found within P");
    p.close();
    p.a.restart();
    assert_eq!(p.a.table.found.get(&t), Some(&vec![P]), "set again from the store at the start");
    p.a.table.wanted.remove(&t);
    p.a.restart();
    assert_eq!(p.a.table.found.get(&t), None, "found no more once not wanted");
    p.a.restart();
    p.a.table.wanted.insert(t);
    p.a.settle();
    assert_eq!(p.a.table.found.get(&t), None, "its row went with it");
}

// spec/sync-opens.md §4 (Wanted: Found with an open covering the thing; Covers: for a thing unit
// in the stub class, by its thing's role on what the open covers): `a` wants unit 5's thing, which
// `b` reads under Q alone, P covering it for a stub peer only (it holds sync on a thing P covers):
// `a` is told it found within P (fails with Found judged by what covers the thing's content).
#[test]
fn a_wanted_holder_is_found_within_an_open_covering_what_it_holds() {
    const Q: Tid = Tid::from_bytes([0xdd; 15]);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..1);
    holds_under_p(&mut b, 0..1);
    b.table.set_unit(nth(5), Some((osis_sync::types::Holding::Read, &[(Q, osis_base::Role::Read)])));
    b.table.cover_stub(nth(5), P);
    let t = nth(5).tid;
    a.table.wanted.insert(t);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert_eq!(p.a.table.found.get(&t), Some(&vec![P]), "found within P");
}

/// `a` wants unit 5's thing T, which `b` reads under Q alone (no open of `a`'s covers it), its
/// record chain [X] up to its first sharing point X; `b` answers Head of each of `heads` (the
/// public's role there by `b`'s role parts). What `a` is found of T.
fn found_by_the_public(heads: &[Tid]) -> Option<Vec<Tid>> {
    const Q: Tid = Tid::from_bytes([0xdd; 15]);
    const X: Tid = Tid::from_bytes([0xee; 15]);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..1);
    holds_under_p(&mut b, 0..1);
    b.table.set_unit(nth(5), Some((osis_sync::types::Holding::Read, &[(Q, osis_base::Role::Read)])));
    let t = nth(5).tid;
    b.table.chains.insert(t, vec![X]);
    b.table.heads_answered.extend(heads.iter().map(|h| Unit::thing(*h)));
    a.table.wanted.insert(t);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    p.a.table.found.get(&t).cloned()
}

// spec/sync-opens.md §4 (Wanted: where the public holds a role on the thing by the role parts
// it holds, that first sharing point): the public's role on the thing finds it, named with its
// first sharing point X; the public's role on X alone (a record grant on the chain lowered) finds
// nothing, so an asker with no role learns nothing of T (fails with the public judged on X).
#[test]
fn the_public_finds_a_wanted_thing_by_its_role_on_the_thing() {
    let x = Tid::from_bytes([0xee; 15]);
    assert_eq!(found_by_the_public(&[nth(5).tid]), Some(vec![x]), "found within X");
    assert_eq!(found_by_the_public(&[x]), None, "the public on X alone finds nothing");
}

/// `a` and `b` met under P; `b` reads unit 5 under Q alone, no open of `a`'s covering it, its
/// thing T the public's by `b`'s role parts when `public`.
fn met_asking(public: bool) -> Pair {
    const Q: Tid = Tid::from_bytes([0xdd; 15]);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..1);
    holds_under_p(&mut b, 0..1);
    b.table.set_unit(nth(5), Some((osis_sync::types::Holding::Read, &[(Q, osis_base::Role::Read)])));
    if public {
        b.table.heads_answered.insert(nth(5));
    }
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    p
}

// spec/sync-opens.md §4 (Wanted: named once per record, a Wants answered): `a` comes to want T
// and its Wants is lost with the connection; on the record's next connection it is named again,
// and `b` finds it (fails with the record told at the Wants' send).
#[test]
fn a_wants_lost_with_its_connection_is_told_on_the_next() {
    let mut p = met_asking(true);
    let t = nth(5).tid;
    p.a.table.wanted.insert(t);
    p.a.settle();
    assert!(!of_kind(&p.a.pipe.sent, 53).is_empty(), "a Wants went");
    p.close();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.a.table.found.contains_key(&t), "found on the next connection");
}

// spec/sync-opens.md §4 (Asks: an ask goes once its Found is answered): `b` answers `a`'s ask of
// T once the public comes to hold a role on it, and the Found is lost with the connection; on
// the record's next connection `b` answers it again (fails with the ask dropped at the Found's
// send).
#[test]
fn a_found_lost_with_its_connection_is_sent_on_the_next() {
    let mut p = met_asking(false);
    let t = nth(5).tid;
    p.a.table.wanted.insert(t);
    p.settle();
    assert!(!p.a.table.found.contains_key(&t), "nothing finds T yet");
    p.b.table.answer_head(nth(5));
    p.b.settle();
    assert!(!of_kind(&p.b.pipe.sent, 54).is_empty(), "a Found went");
    p.close();
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.a.table.found.contains_key(&t), "found on the next connection");
}

/// The Wants `a` sent in `log` from `from` on: whether each is whole, and its addresses.
fn wants_sent(log: &[(bool, Msg)], from: usize) -> Vec<(bool, usize)> {
    log[from..].iter().filter_map(|(by_a, m)| match m {
        Msg::Wants { whole, items, .. } if *by_a => Some((*whole, items.len())),
        _ => None,
    }).collect()
}

// spec/sync-opens.md §4 (Wanted: a record told only up to a position below the one a wanted
// thing last left the log at is named every wanted thing whole, and the peer keeps no other
// ask): `a` wants T and U, `b` holding both and answering neither yet, then wants T no more
// in a way its record's peer is not told: `lost`. On the record's next connection `a` names U
// alone, whole; `b`, coming to answer both, finds U and sends nothing of T. Without the whole
// naming `b` keeps the ask of T and sends a Found of it. A reconnect after that names nothing.
fn a_thing_wanted_no_more_untold_is_asked_no_more(lost: fn(&mut Pair)) {
    let mut p = met_asking(false);
    p.b.table.set_unit(nth(6), Some((osis_sync::types::Holding::Read, &[(Tid::from_bytes([0xdd; 15]), osis_base::Role::Read)])));
    p.b.settle();
    let (t, u) = (nth(5).tid, nth(6).tid);
    p.a.table.wanted.extend([t, u]);
    p.settle();
    assert!(p.a.table.found.is_empty(), "nothing finds either yet");
    p.a.table.wanted.remove(&t);
    lost(&mut p);
    let from = p.log.len();
    p.connect(2, account(1), account(2));
    p.run();
    assert_eq!(wants_sent(&p.log, from), [(true, 1)], "what is wanted now, whole");
    for s in [nth(5), nth(6)] {
        p.b.table.answer_head(s);
    }
    let from = p.log.len();
    p.settle();
    let found: Vec<usize> = p.log[from..].iter().filter_map(|(_, m)| if let Msg::Found { items, .. } = m { Some(items.len()) } else { None }).collect();
    assert_eq!(found, [1], "b answers the ask of U alone");
    assert!(p.a.table.found.contains_key(&u) && !p.a.table.found.contains_key(&t));
    let from = p.log.len();
    p.close();
    p.connect(3, account(1), account(2));
    p.run();
    assert_eq!(wants_sent(&p.log, from), [], "told: a reconnect names nothing");
}

// wanted no more while no connection holds the record
#[test]
fn a_thing_wanted_no_more_while_away_is_asked_no_more() {
    a_thing_wanted_no_more_untold_is_asked_no_more(|p| {
        p.close();
        p.a.settle();
    });
}

// named wanted no more on a connection lost before the peer read it
#[test]
fn a_thing_named_wanted_no_more_on_a_lost_connection_is_asked_no_more() {
    a_thing_wanted_no_more_untold_is_asked_no_more(|p| {
        p.a.settle();
        assert!(!of_kind(&p.a.pipe.sent, 53).is_empty(), "a Wants went");
        p.close();
    });
}

// wanted no more in a step that never ran: the next start finds the log's entry of it
#[test]
fn a_thing_wanted_no_more_in_a_lost_step_is_asked_no_more() {
    a_thing_wanted_no_more_untold_is_asked_no_more(|p| {
        p.close();
        p.a.restart();
    });
}

// spec/sync-opens.md §4 (Wanted): a thing named wanted no more on a connection, the Wants
// answered, is told: the record's next connection names nothing (fails with the answer to a
// Wants naming a thing wanted no more telling the record nothing: every reconnect after one
// names the wanted things whole).
#[test]
fn a_thing_named_wanted_no_more_and_answered_is_told() {
    let mut p = met_asking(false);
    let t = nth(5).tid;
    p.a.table.wanted.insert(t);
    p.settle();
    p.a.table.wanted.remove(&t);
    p.settle();
    let from = p.log.len();
    p.close();
    p.connect(2, account(1), account(2));
    p.run();
    assert_eq!(wants_sent(&p.log, from), [], "nothing to name");
    p.b.table.answer_head(nth(5));
    let from = p.log.len();
    p.settle();
    assert!(!p.log[from..].iter().any(|(_, m)| matches!(m, Msg::Found { .. })), "the ask ended on the connection");
}

/// `a` follows H (`nth(9)`) as a stub, P covering it in the stub class, and names H's thing
/// unit within P, which `b` does not sync: met, H not shared.
fn stub_asked() -> Pair {
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..1);
    holds_under_p(&mut b, 0..1);
    a.table.set_unit(nth(9), Some((osis_sync::types::Holding::Stub, &[])));
    a.table.cover_stub(nth(9), P);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert!(!p.a.open(p.ca, &nth(9)), "not shared yet");
    p
}

/// `b` comes to read H, P covering it at sync only: H is nameable within no open of `b`'s.
fn b_reads_h(p: &mut Pair) {
    p.b.table.set_unit(nth(9), Some((osis_sync::types::Holding::Read, &[(P, osis_base::Role::Sync)])));
    p.b.settle();
}

// spec/sync-opens.md §4 (Asks): a stub's thing unit named within P that the other side does not
// sync is asked; once it reads it (nameable within no open), the ask names it within P and it
// is shared (fails with only wanted things asked: nobody names H again).
#[test]
fn a_stub_named_that_the_other_does_not_share_yet_is_asked() {
    let mut p = stub_asked();
    b_reads_h(&mut p);
    p.run();
    assert!(p.a.open(p.ca, &nth(9)) && p.b.open(p.cb, &nth(9)), "the ask answered: H shared");
}

// spec/sync-opens.md §4 (Asks), §3 (Record: what a record keeps): the ask is kept in the record:
// `b` comes to read H while apart and restarted, and names H at the reconnect.
#[test]
fn a_stub_ask_outlasts_a_restart() {
    let mut p = stub_asked();
    p.close();
    p.b.restart();
    b_reads_h(&mut p);
    p.connect(2, account(1), account(2));
    p.run();
    assert!(p.a.open(p.ca, &nth(9)) && p.b.open(p.cb, &nth(9)), "the ask answered at the reconnect");
}

/// `a` holds H (`nth(9)`) as `a_holds` (a stub, or read with no open covering it), covered in
/// the stub class by Q alone, and by P too where `covered`; `b` reads H, P covering it at read,
/// where `b_reads`. They meet under P (at read), `a` listing (it names fewer units there) unless
/// `b_lists`: the pair, and whether any statement of `a`'s named H.
fn stub_met(a_holds: osis_sync::types::Holding, covered: bool, b_reads: bool, b_lists: bool) -> (Pair, bool) {
    const Q: Tid = Tid::from_bytes([0xdd; 15]);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..if b_lists { 4 } else { 1 });
    holds_under_p(&mut b, 0..1);
    a.table.set_unit(nth(9), Some((a_holds, &[])));
    a.table.cover_stub(nth(9), Q);
    if covered {
        a.table.cover_stub(nth(9), P);
    }
    if b_reads {
        b.table.set_unit(nth(9), Some((osis_sync::types::Holding::Read, &[(P, osis_base::Role::Read)])));
    }
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    let h = nth(9).name();
    let named = p.log.iter().any(|(by_a, m)| *by_a && matches!(m, Msg::Units { units, .. } if units.iter().any(|(n, c)| *n == h && c.is_some())));
    (p, named)
}

// spec/sync-opens.md §4 (Finding units: a stub's thing unit is named within an open that covers
// it in the stub class by the naming side's judgement): `a`'s stub H, covered by Q alone, is
// named to no peer it meets under P that has not named H there, so `b`, holding no H, learns
// nothing of it (fails with stubs named in every open); control: covered by P too, it is named.
#[test]
fn a_stub_is_named_only_within_an_open_covering_it() {
    use osis_sync::types::Holding::Stub;
    assert!(!stub_met(Stub, false, false, true).1, "H named within P, which does not cover it");
    assert!(stub_met(Stub, true, false, true).1, "H named within P, which covers it");
}

// spec/sync-opens.md §4 (Finding units: named only where the naming side judges the open covers
// it, never on the peer's word): `b` lists, naming H within P as a reader; `a`, judging P does
// not cover its stub H, names nothing of it and H is not shared, so a peer naming a thing it
// holds no role on through P learns nothing of `a`'s stub (fails with a stub named in answer to
// a peer naming it in another class).
#[test]
fn a_stub_is_named_to_no_peer_naming_it_within_an_open_not_covering_it() {
    let (p, named) = stub_met(osis_sync::types::Holding::Stub, false, true, true);
    assert!(!named, "H named within P");
    assert!(!p.a.open(p.ca, &nth(9)) && !p.b.open(p.cb, &nth(9)), "H shared within P");
}

// spec/sync-opens.md §4 (Finding units: a thing unit held read is named in the stub class
// within an open covering its thing in the stub class below read; Source: a stub at both), the
// reader behind on a lowering: `a` reads H, P covering it in the stub class alone (a record
// grant P once held, lowered), `b` reads H through P. Whichever side lists, `a` names H as a
// stub and H is shared as a stub both ways: each is served the other's role entries alone, the
// lowering among them (fails with a reader naming H as a stub only in answer, `a` listing).
#[test]
fn a_reader_names_a_thing_an_open_covers_below_read_as_a_stub() {
    for b_lists in [false, true] {
        let (p, named) = stub_met(osis_sync::types::Holding::Read, true, true, b_lists);
        assert!(named, "b lists {b_lists}: H named within P");
        let (ma, mb) = (p.a.opens.member(p.ca, &nth(9)).cloned(), p.b.opens.member(p.cb, &nth(9)).cloned());
        let stub = osis_sync::types::SourceClass::Stub;
        for (who, m) in [("a", ma), ("b", mb)] {
            let m = m.unwrap_or_else(|| panic!("b lists {b_lists}: H shared at {who}"));
            assert_eq!((m.class, m.own), (stub, stub), "b lists {b_lists}: {who}'s classes of H");
        }
    }
}

// spec/sync-opens.md §4 (Finding units: a stub's thing unit is named unasked; Rounds: the peer's
// statements of a round are those it made in it): both read H through P. `a` loses P's read
// secret, so its open falls to sync and lists again while it still holds H read, naming nothing
// of it; it then holds H as a stub, the round still under way. It names H in the stub class, and
// H is shared as a stub, so `a` is still served H's role entries, a later grant among them
// (failed: `b`'s statement of the round before counted as one of this round, H read as named in
// answer to it already, and neither side named H again: a removed reader granted again found
// no holder).
#[test]
fn a_reader_made_a_stub_while_its_open_lists_again_names_it() {
    use osis_sync::types::Holding::Stub;
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..1);
    holds_under_p(&mut b, 0..1);
    a.settle();
    b.settle();
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    let h = nth(0);
    assert_eq!(p.a.opens.member(p.ca, &h).map(|m| m.own), Some(SourceClass::Reader), "shared as a reader");
    p.a.table.set_point(P, Some(crate::harness::scripted::store(&StepKeys::new(7, 0))));
    p.a.settle();
    p.a.table.set_unit(h, Some((Stub, &[(P, osis_base::Role::Read)])));
    p.settle();
    let stub = Some(SourceClass::Stub);
    assert_eq!((p.a.opens.member(p.ca, &h).map(|m| m.own), p.b.opens.member(p.cb, &h).map(|m| m.class)), (stub, stub), "H shared as a stub at `a`");
}

// spec/sync-opens.md §4 (Changes: the found position rises to a page's end once its answer is
// read): changes named on a connection that ends before any arrives are named again at the next
// reconnect, and found then.
#[test]
fn changes_named_on_a_lost_connection_are_named_again() {
    let (_, mut p) = first_contact(20, 20);
    p.close();
    holds_under_p(&mut p.a, 20..23);
    holds_under_p(&mut p.b, 20..23);
    p.a.settle();
    p.b.settle();
    p.connect(2, account(1), account(2));
    route_with(&mut p, |_, _, m| (!matches!(m, Msg::Units { kind: osis_proto::UnitsKind::Name, .. })).then_some(m));
    assert!(!p.a.open(p.ca, &nth(20)), "the names were lost");
    p.close();
    p.log.clear();
    p.connect(3, account(1), account(2));
    p.run();
    assert!((20..23).all(|i| p.a.open(p.ca, &nth(i)) && p.b.open(p.cb, &nth(i))));
    assert_eq!(units_named(&p.log), 6, "named again, nothing listed");
}

// spec/sync-opens.md §6 (outdated: superseding entries judged per entry from what this node holds now); Routes RT_grows,
// the engine's half of `Creds::superseding`: node 2 reads t; node 0 rotates t while node 2 is away.
// When the rotation reaches node 2, the superseding entries of each epoch it supersedes grow there
// (`Engine::superseding_mark`), and `Engine::superseding_marks`, which makes t due so outdated opens are judged
// again (`an_outdated_members_service_follows_its_superseding_entries`), moves with them; while no
// superseding mark moves, neither does it.
#[test]
fn a_rotation_moves_the_superseding_marks_of_what_it_supersedes() {
    use osis_base::Role;
    let (mut w, t, _) = crate::harness::history::three(crate::harness::history::Gives::Reads, 2);
    let s = Unit::thing(t);
    // every epoch of t node 2 holds a secret of
    let rc = w.engine(2).read_credentials(&s).unwrap().unwrap();
    let mut old: Vec<_> = rc.read.iter().map(|r| (Role::Read, r.epoch)).chain(rc.held.iter().map(|h| (Role::Sync, h.epoch))).collect();
    old.sort();
    old.dedup();
    assert!(!old.is_empty(), "node 2 reads t");
    let marks = |w: &mut crate::harness::World| (old.iter().map(|(r, e)| w.engine(2).superseding_mark(&s, *r, e).unwrap()).collect::<Vec<_>>(), w.engine(2).superseding_marks(&s).unwrap());
    let was = marks(&mut w);
    w.partition(0, 2);
    w.partition(1, 2);
    w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Sync, Role::Read], &[])).unwrap().expect("a rotation");
    w.run();
    assert_eq!(marks(&mut w), was, "nothing reached node 2: no mark moved");
    w.heal();
    w.run();
    let now = marks(&mut w);
    assert!(now.0.iter().zip(&was.0).any(|(a, b)| a != b), "the rotation grew the superseding entries of an epoch it supersedes");
    assert_ne!(now.1, was.1, "and moved the superseding marks");
}

// issues/resource-limits.md (Stranger records evict honest ones): a peer sharing nothing, proving a fresh thing, makes a
// record holding its filter; past RECORD_BUDGET the least recently used record goes, so the
// honest peer's (holding S as a member) goes and the stranger's stays. Fails until records are
// bounded by who pays (issues/resource-limits.md).
#[test]
#[ignore = "issues/resource-limits.md"]
fn repro_a_stranger_record_evicts_an_honest_one() {
    let mut p = readers();
    let honest = p.a.opens.record(p.ca).unwrap();
    p.close();
    let mut adv = Adv::connect(&mut p.a, false, [0xc3; 32], [0xd4; 32], account(9));
    let id = adv.id();
    adv.send(&mut p.a, Msg::Resume { id, nonce: [0x55; 32], tags: Vec::new() });
    let ms: Vec<[u8; 32]> = (0..20_000u32).map(|i| { let mut m = [0u8; 32]; m[..4].copy_from_slice(&i.to_be_bytes()); m }).collect();
    adv.filter(&mut p.a, &ms, &sid(42));
    p.a.flush();
    let stranger = p.a.opens.record(adv.peer).expect("the stranger has a record");
    let total = p.a.store.with_read(|t| t.records_total()).unwrap();
    p.a.closed(adv.peer);
    // a budget holding the honest record but not both (the default holds the honest one and a
    // few dozen such strangers at the format's largest filter)
    p.a.opens.set_record_budget(total - 1);
    p.a.flush();
    p.a.store.with_read(|t| {
        assert!(t.record(&stranger)?.is_none() || t.record(&honest)?.is_some(), "a stranger's record evicted the honest one");
        Ok(())
    }).unwrap();
}


// spec/sync-opens.md §5 HeadMoved (when its head claim keys of P move, its head as it was): a
// store shows a new head claim key at the same head, and a claimant it answers Head, which tests
// another claim key and so holds nothing open, is told by a HeadMoved and asks Head again.
#[test]
fn a_new_head_claim_key_is_a_head_move() {
    let s0 = StepKeys::new(1, 0);
    let other = osis_crypto::SigningSecret::from_seed(&osis_crypto::Secret32::from_bytes([4; 32]));
    let mut g = Side::new(1);
    let mut k = Side::new(2);
    g.table.set(S, Some(claimant(&s0, &claim_key())));
    k.table.set(S, Some(store_claiming(&s0, &[other.verifying_key().to_bytes()])));
    k.table.heads_answered.insert(S);
    let mut p = Pair::new(g, k, Proven::default(), Proven::default());
    p.run();
    assert!(!p.a.open(p.ca, &S));
    let heads = |p: &Pair| p.log.iter().filter(|(by_a, m)| *by_a && matches!(m, Msg::Head { unit_tid, .. } if *unit_tid == S.tid)).count();
    assert_eq!(heads(&p), 1, "asked Head once");
    p.b.table.set(S, Some(store_claiming(&s0, &[other.verifying_key().to_bytes(), claim_key().verifying_key().to_bytes()])));
    p.settle();
    let told = p.log.iter().filter(|(by_a, m)| !*by_a && matches!(m, Msg::HeadMoved { unit_tid } if *unit_tid == S.tid)).count();
    assert_eq!((told, heads(&p)), (1, 2), "told, and asked again");
}

// spec/sync-set.md §2 Kept units at readers (a reader holds T's kept unit while a connection up
// holds a record keeping it asked, a peer naming it in the store class, and an open there covers
// T): `a` reads T; a store of T names T's kept unit within their open of T. `a` founds the kept
// unit, then lets it go once that connection ends (no member holds it).
#[test]
fn a_store_naming_a_kept_unit_founds_it_at_a_reader_while_connected() {
    let (st, t) = (StepKeys::new(1, 0), S.tid);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    a.set(Unit::thing(t), Some(reader(&st, &[])));
    b.set(Unit::kept(t), Some(store(&st)));
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert_eq!(p.a.opens.founding(), vec![(t, true)], "founded while connected");
    p.close();
    assert_eq!(p.a.opens.founding(), vec![(t, false)], "gone with the connection");
}

// spec/sync-set.md §2 Kept units at readers (a connection up holds the record): as above, but
// the record stays in memory once its connection ends (it keeps a member, T's thing unit), its
// statements and opens with it. The kept unit goes with the connection all the same.
#[test]
fn a_kept_record_left_in_memory_founds_nothing_once_its_connection_ends() {
    let (st, t) = (StepKeys::new(1, 0), S.tid);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    a.set(Unit::thing(t), Some(reader(&st, &[])));
    b.set(Unit::thing(t), Some(reader(&st, &[])));
    b.set(Unit::kept(t), Some(store(&st)));
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert_eq!(p.a.opens.founding(), vec![(t, true)], "founded while connected");
    assert_eq!(p.a.opens.founding(), vec![], "and confirmed");
    p.close();
    p.a.flush();
    assert_eq!(p.a.opens.records_in_memory(), 1, "the record stays in memory");
    assert_eq!(p.a.opens.founding(), vec![(t, false)], "gone with the connection");
}

// spec/sync-set.md §2 Kept units at readers (some peer record holds that unit shared with a
// peer that declared the store class there): founded, `a` holds T's kept unit and shares it with
// the store; the connection ends and the record, kept in memory, still holds it shared; evicted,
// it holds it no more.
#[test]
fn a_kept_unit_shared_with_a_store_stays_founded_while_its_record_holds_it() {
    let (st, t) = (StepKeys::new(1, 0), S.tid);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    a.set(Unit::thing(t), Some(reader(&st, &[])));
    b.set(Unit::thing(t), Some(reader(&st, &[])));
    b.set(Unit::kept(t), Some(store(&st)));
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert_eq!(p.a.opens.founding(), vec![(t, true)], "founded while connected");
    p.a.set(Unit::kept(t), Some(reader(&st, &[])));
    p.settle();
    assert!(p.a.open(p.ca, &Unit::kept(t)), "shared with the store");
    assert_eq!(p.a.opens.founding(), vec![], "and confirmed");
    p.close();
    p.a.flush();
    assert_eq!(p.a.opens.founding(), vec![], "the record kept in memory holds it shared");
    p.a.opens.set_record_budget(0);
    p.a.flush();
    assert_eq!(p.a.opens.records_in_memory(), 0, "evicted");
    assert_eq!(p.a.opens.founding(), vec![(t, false)], "no record holds it");
}

// spec/sync-set.md §2 Kept units at readers: the store names T's kept unit before `a` reads T
// (`a` follows T as a stub); once `a` comes to read T, the kept unit is founded.
#[test]
fn a_kept_unit_asked_before_its_reader_reads_is_founded_once_it_reads() {
    let (st, t) = (StepKeys::new(1, 0), S.tid);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    a.set(Unit::thing(t), Some(store(&st)));
    b.set(Unit::kept(t), Some(store(&st)));
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert_eq!(p.a.opens.founding(), vec![], "a reads nothing of T");
    p.a.set(Unit::thing(t), Some(reader(&st, &[])));
    p.settle();
    assert_eq!(p.a.opens.founding(), vec![(t, true)], "founded once a reads T");
}

// spec/sync-set.md §2 Kept units at readers (an open there covering T): `b` names T's kept unit
// in the store class within their open of T, while `a` reads T covered by Q alone. Their open of
// Q opening founds the kept unit, and closing it lets the kept unit go, with nothing else moving.
#[test]
fn an_open_covering_t_moving_moves_its_kept_unit_at_a_reader() {
    let (st, sq, t, q) = (StepKeys::new(1, 0), StepKeys::new(3, 0), S.tid, sid(0x33).tid);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    a.set(Unit::thing(t), Some(reader(&st, &[])));
    a.table.set_unit(Unit::thing(t), Some((osis_sync::types::Holding::Read, &[(q, osis_base::Role::Read)])));
    b.set(Unit::kept(t), Some(store(&st)));
    b.table.set_point(q, Some(store(&sq)));
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert_eq!(p.a.opens.founding(), vec![], "no open covers T");
    p.a.table.set_point(q, Some(reader(&sq, &[])));
    p.settle();
    assert_eq!(p.a.opens.founding(), vec![(t, true)], "Q's open covers T");
    p.a.table.set_point(q, None);
    p.settle();
    assert_eq!(p.a.opens.founding(), vec![(t, false)], "Q's open closed");
}

/// `a` reads `n` things under P, `b` keeps each in a blind store under P, naming its kept unit
/// there; once every kept unit is founded at `a`, `a` stops reading the first: the kept units at
/// readers judged, and what moved.
fn founding_after_one_goes(n: u32) -> (u64, Vec<(Tid, bool)>) {
    let st = StepKeys::new(7, 0);
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    holds_under_p(&mut a, 0..n);
    b.table.set_point(P, Some(store(&st)));
    for i in 0..n {
        b.table.set_unit(Unit::kept(nth(i).tid), Some((osis_sync::types::Holding::Unread, &[(P, osis_base::Role::Sync)])));
    }
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    assert_eq!(p.a.opens.founding().len(), n as usize, "every kept unit founded");
    assert_eq!(p.a.opens.founding(), vec![], "and confirmed");
    osis_base::costs::take();
    p.a.table.set_unit(nth(0), None);
    p.settle();
    let moved = p.a.opens.founding();
    let judged = osis_base::costs::take().into_iter().filter(|(k, ..)| *k == "opens: kept units at readers judged").map(|(.., n)| n).sum();
    (judged, moved)
}

// spec/sync-set.md §2 Kept units at readers, Cost: a reader that stops reading one thing judges
// that thing's kept unit alone, at n and 10n kept units named.
#[test]
fn a_thing_read_no_more_judges_its_kept_unit_alone() {
    let (small, moved) = founding_after_one_goes(10);
    assert_eq!(moved, vec![(nth(0).tid, false)], "the first kept unit goes");
    let (large, _) = founding_after_one_goes(100);
    assert_eq!((small, large), (1, 1));
}


// spec/sync-opens.md §6 Judging (whether or not a connection holds the record), Outdated: `a`'s
// head moves past the epoch its open with `b` was by while no connection holds their record
// (after a restart too, the record read back from its rows): the open is outdated there in that
// step, and the member is outdated on the next connection.
#[test]
fn a_head_move_while_away_outdates_the_records_open() {
    for restart in [false, true] {
        let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
        let mut p = readers();
        assert!(p.a.opens.members(p.ca).get(&S).is_some_and(|m| m.outdated.is_none()), "whole");
        let rid = p.a.opens.record(p.ca).unwrap();
        p.close();
        if restart {
            p.a.restart();
        }
        p.a.table.epochs.insert(s0.read, 0);
        p.a.table.epochs.insert(s0.pk(), 0);
        p.a.set(S, Some(reader(&s1, std::slice::from_ref(&s0))));
        let away = p.a.opens.member_at(osis_sync::store::Source::Record(rid), &S).map(|m| m.outdated.is_some());
        assert_eq!(away, Some(true), "restart {restart}: outdated while away");
        p.connect(2, account(1), account(2));
        p.run();
        assert!(p.a.opens.members(p.ca).get(&S).is_some_and(|m| m.outdated.is_some()), "restart {restart}: outdated on the next connection");
    }
}

// ---- opens as a verdict (spec/sync-opens.md §4 One open rule, §6) ----

/// Whether `sent` states K's open (`level` none: closed).
fn states_open(sent: &[(osis_sync::types::ConnId, Msg)], level: Option<u64>) -> bool {
    sent.iter().any(|(_, m)| matches!(m, Msg::Units { tid, kind: osis_proto::UnitsKind::Open, n, .. } if *tid == K.tid && level.is_none_or(|l| *n == l)))
}

// spec/sync-opens.md §3 (Statements: a statement of an open is its sender's verdict), §4 (The
// rule): Adv states K closed beside the open K holds by Adv's proof: K's open stands (it states
// nothing) and shares nothing; Adv stating it open again shares K's unit again with no Hit
// (failed while the peer's close closed this side's open: both ends closed for good where the
// two crossed, OVC_peercloses).
#[test]
fn a_close_binds_only_its_sender() {
    let s0 = StepKeys::new(1, 0);
    let (mut k, mut adv) = store_dialed_by_adv(&s0, [2; 32]);
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
    adv.find(&mut k, K.tid, SourceClass::Store);
    assert!(k.open(adv.peer, &K), "shared");
    adv.send(&mut k, Msg::Units { tid: K.tid, kind: osis_proto::UnitsKind::Open, n: 0, round: 0, units: Vec::new(), more: false, at: None });
    let sent = k.sent();
    assert!(!k.open(adv.peer, &K), "the peer closed: shared no more");
    assert!(!states_open(&sent, None), "K's open stands: nothing stated: {sent:?}");
    adv.find(&mut k, K.tid, SourceClass::Store);
    assert!(k.open(adv.peer, &K), "open at both again, no Hit");
}

// spec/sync-opens.md §6 (Service mark: the proven credentials and what decides each one's
// superseding entries; Served out): a removed holder served out by its s0 proof proves s1 too:
// the mark moves, so the open is outdated again and serves what supersedes both (failed while a
// credential served out stayed spent and the served mark covered one epoch: OLC_mark).
#[test]
fn a_second_proof_after_served_out_is_served() {
    let (s0, s1, s2) = (StepKeys::new(1, 0), StepKeys::new(1, 1), StepKeys::new(1, 2));
    let mut k = Side::new(3);
    k.table.set(K, Some(store_with(&s2, &[&s1, &s0])));
    for (n, st) in [(0, &s0), (1, &s1), (2, &s2)] {
        k.table.epochs.insert(st.pk(), n);
    }
    k.table.removed.insert(K.tid);
    k.settle();
    let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
    hit_once(&mut k, &mut adv);
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s0)])[0].code, Code::OK);
    adv.find(&mut k, K.tid, SourceClass::Store);
    served(&mut k, adv.peer, K);
    k.settle();
    assert!(states_open(&k.sent(), Some(0)), "served out");
    adv.send(&mut k, Msg::Units { tid: K.tid, kind: osis_proto::UnitsKind::Answer, n: 0, round: 0, units: Vec::new(), more: false, at: None });
    assert_eq!(adv.offer(&mut k, vec![proof_hit(&adv, &s1)])[0].code, Code::OK);
    k.settle();
    adv.find(&mut k, K.tid, SourceClass::Store);
    let at = k.opens.members(adv.peer).get(&K).and_then(|m| m.outdated.as_ref()).map(|o| o.at.iter().map(|(_, e)| e.n()).collect::<Vec<_>>());
    assert_eq!(at, Some(vec![0, 1]), "outdated again, served what supersedes both");
}

// spec/sync-opens.md §5 (Testing: a proven credential the peer shows anew is Hit again), §4: the
// peer stops following K and follows it again: its additions show its proof again; K, holding
// that proof, Hits it and keeps it once accepted, its open never closing; a refusal (the peer
// holds it no more) drops it and closes the open (failed while a proof stood whatever the peer's
// filter added: OVC_forget, the open one-sided for good).
#[test]
fn a_proof_the_peer_shows_anew_is_hit_again() {
    for accepted in [true, false] {
        let s0 = StepKeys::new(1, 0);
        let mut k = Side::new(3);
        k.set(K, Some(store(&s0)));
        let (mut adv, _) = Adv::dials(&mut k, Proven::default(), [2; 32]);
        adv.filter(&mut k, &[s0.proof], &K);
        let Some(Msg::Offer { id, .. }) = of_kind(&k.sent(), 37).pop() else { panic!("K Hits the s0 proof Adv shows") };
        let ok = |adv: &Adv| osis_proto::SharedItem { code: Code::OK, tag: Some(adv.tag_on(&s0.proof, &K)), sig: None, level: osis_proto::Level::Sync };
        adv.send(&mut k, Msg::Shared { id, items: vec![ok(&adv)], at: None });
        adv.find(&mut k, K.tid, SourceClass::Store);
        assert!(k.open(adv.peer, &K), "open by the answer");
        // an addition showing the proof again
        let (f, b) = (osis_proto::filter::filter_width(1), osis_crypto::kdf::beacon(&s0.proof, K.tid.as_bytes(), &adv.r()));
        let gcs = osis_proto::filter::encode_gcs(&[osis_proto::filter::beacon_value(&b, f)], 0);
        let gid = adv.id();
        adv.send(&mut k, Msg::Beacons { id: gid, generation: 2, base: Some(1), f, lo: 0, hi: 1 << f, gcs, more: false });
        let sent = k.sent();
        let Some(Msg::Offer { id, .. }) = of_kind(&sent, 37).pop() else { panic!("Hit again: {sent:?}") };
        let answer = if accepted { ok(&adv) } else { osis_proto::SharedItem::code(Code::DECLINED) };
        adv.send(&mut k, Msg::Shared { id, items: vec![answer], at: None });
        k.settle();
        let sent = k.sent();
        assert_eq!(states_open(&sent, Some(0)), !accepted, "accepted {accepted}: {sent:?}");
    }
}

/// Routes `p` (`route_heads`); the HeadMoveds of S `b` told and the Heads of S `a` asked.
fn told_and_asked(p: &mut Pair) -> (usize, usize) {
    let mut told = 0;
    let asked = route_heads(p, |by_a, m| {
        told += usize::from(!by_a && matches!(m, Msg::HeadMoved { unit_tid } if *unit_tid == S.tid));
        true
    });
    (told, asked)
}

// spec/sync-opens.md §3 (records in memory): a kept record leaving memory leaves every index of
// it. One whose open was served out holds proofs and no open or member, so it leaves at the
// flush after its connection ends (failed while its proofs kept it indexed under their sharing
// point: named there for good once evicted).
#[test]
fn a_record_served_out_leaves_memory_with_its_index() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let (mut a, mut b) = (Side::new(1), Side::new(2));
    a.table.set(S, Some(reader(&s0, &[])));
    b.table.set(S, Some(reader(&s1, std::slice::from_ref(&s0))));
    for (n, st) in [(0, &s0), (1, &s1)] {
        b.table.epochs.insert(st.pk(), n);
        b.table.epochs.insert(st.read, n);
    }
    b.table.removed.insert(S.tid);
    let mut p = Pair::new(a, b, account(1), account(2));
    p.run();
    served(&mut p.b, p.cb, S);
    p.b.settle();
    p.run();
    assert!(!p.b.open(p.cb, &S), "served out");
    p.close();
    p.b.flush();
    assert_eq!((p.b.opens.records_in_memory(), p.b.opens.records_indexed_gone()), (0, 0));
}

// spec/sync-opens.md §5 (HeadMoved: owed where P is not served whole to the peer), §6 (Served
// out: a role's return ends it): a removed reader behind its source is served out, the source's
// open closing; granted again, the open is back outdated with no exchange, and the grant's claim
// key then shows at the source's head. Nothing the reader holds moved and it judges its own open
// whole, so it asks Head only once told (failed while a head move was told only where no open
// was held: OVC_notopen).
#[test]
fn a_holder_served_out_then_granted_again_is_told_the_head_and_asks() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    a.table.set(S, Some(reader(&s0, &[])));
    b.table.set(S, Some(reader(&s1, std::slice::from_ref(&s0))));
    for (n, st) in [(0, &s0), (1, &s1)] {
        b.table.epochs.insert(st.pk(), n);
        b.table.epochs.insert(st.read, n);
    }
    b.table.removed.insert(S.tid);
    let mut p = Pair::new(a, b, account(1), account(2));
    told_and_asked(&mut p);
    let outdated = |p: &Pair| p.b.opens.members(p.cb).get(&S).map(|m| m.outdated.is_some());
    assert_eq!(outdated(&p), Some(true), "shared, the source's member outdated");
    assert_eq!(p.a.opens.members(p.ca).get(&S).map(|m| m.outdated.is_some()), Some(false), "the reader judges its open whole");
    served(&mut p.b, p.cb, S);
    p.b.settle();
    told_and_asked(&mut p);
    assert_eq!(outdated(&p), None, "served out");
    // granted again: the role is back
    p.b.table.removed.remove(&S.tid);
    let mut c = reader(&s1, std::slice::from_ref(&s0));
    c.superseding = [1; 32];
    p.b.set(S, Some(c.clone()));
    assert_eq!(told_and_asked(&mut p), (0, 0), "no head moved: nothing told or asked");
    assert_eq!(outdated(&p), Some(true), "outdated again, no Hit");
    // the grant's claim key shows at the head
    c.shows.push(osis_sync::opens::cred::Shown::ClaimKey(claim_key().verifying_key().to_bytes()));
    p.b.set(S, Some(c));
    assert_eq!(told_and_asked(&mut p), (1, 1), "told beside the outdated open, and Head asked");
}

// spec/sync-opens.md §5 (HeadMoved: owed while P's head is past the record's `acked_pos`): a
// HeadMoved told at the head's move is lost with its connection, before any filter generation
// past the move is acknowledged; the record's next connection tells it again and the peer asks
// Head (failed with a HeadMoved owed by its connection alone: OVC_noretell).
#[test]
fn a_head_moved_lost_with_its_connection_is_told_again() {
    let mut p = behind_pair();
    told_and_asked(&mut p);
    p.b.set(S, Some(reader(&StepKeys::new(1, 2), &[])));
    let lost = p.b.sent();
    assert!(lost.iter().any(|(_, m)| matches!(m, Msg::HeadMoved { unit_tid } if *unit_tid == S.tid)), "told at the move: {lost:?}");
    p.close();
    p.connect(2, account(1), account(2));
    assert_eq!(told_and_asked(&mut p), (1, 1), "told again on the record's next connection, Head asked");
    p.close();
    p.connect(3, account(1), account(2));
    assert_eq!(told_and_asked(&mut p), (0, 0), "acknowledged: told no more");
}

// spec/sync-opens.md §4 (One open rule: each side opens on its own proof judged on what it holds
// now), §3 (Statements: a statement is its sender's verdict): a reader Hits by its s0 proofs
// and holds s0 no more when the answer comes: the answer opens nothing there, and the open the
// peer made on the Hit shares nothing; holding s0 again, the reader Hits again and S is shared
// (failed while an answer opened by a credential gone meanwhile; before opens were verdicts the
// peer's open then stood for good).
#[test]
fn a_credential_dropped_before_its_answer_opens_nothing() {
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut a = Side::new(1);
    let mut b = Side::new(2);
    a.set(S, Some(reader(&s0, &[])));
    // the source tests nothing, so the reader's Hits alone open S
    let mut source = reader(&s0, &[]);
    source.tests.clear();
    b.set(S, Some(source));
    let mut p = Pair::new(a, b, account(1), account(2));
    let mut held = Vec::new();
    route_with(&mut p, |by_a, _, m| {
        if !by_a && matches!(m, Msg::Shared { .. }) {
            held.push(m);
            return None;
        }
        Some(m)
    });
    assert!(!held.is_empty(), "the reader's Hits are accepted, their answers on the way");
    p.a.set(S, Some(reader(&s1, &[])));
    for m in held {
        p.a.take(p.ca, incoming(m));
    }
    let sent = p.a.sent();
    assert!(!sent.iter().any(|(_, m)| matches!(m, Msg::Units { tid, kind: osis_proto::UnitsKind::Open, n, .. } if *tid == S.tid && *n != 0)), "the reader states no open: {sent:?}");
    for (c, m) in sent {
        if c == p.ca {
            p.b.take(p.cb, incoming(m));
        }
    }
    route_all(&mut p);
    assert!(!p.a.open(p.ca, &S) && !p.b.open(p.cb, &S), "nothing shared");
    p.a.set(S, Some(reader(&s0, &[])));
    route_all(&mut p);
    assert!(p.a.open(p.ca, &S) && p.b.open(p.cb, &S), "held again: Hit again and shared");
}

// spec/sync-opens.md §5 (HeadMoved: owed where the peer states P closed, whatever this side's
// open): a reader stops following S and follows it again holding nothing; its source still
// counts the read proof it proved, so the source's open stands whole, one-sided. The source's
// sync head moves, its read epoch as it was: the open stays whole, and the reader, holding
// nothing that moved, asks Head again only once told (failed with no head move told beside a
// whole open: OLC_noclosed).
#[test]
fn a_head_move_is_told_to_a_peer_stating_p_closed_beside_a_whole_open() {
    use osis_sync::opens::cred::{Shown, Tested};
    let (s0, s1) = (StepKeys::new(1, 0), StepKeys::new(1, 1));
    let mut p = readers();
    p.b.table.heads_answered.insert(S);
    p.a.set(S, None);
    told_and_asked(&mut p);
    assert!(!p.b.open(p.cb, &S), "the reader closed: shared no more");
    p.a.set(S, Some(osis_sync::opens::holds::Creds { holding: Some(osis_sync::types::Holding::Read), ..Default::default() }));
    assert_eq!(told_and_asked(&mut p), (0, 1), "following again with no head, it asks Head");
    // the sync head moves, the read epoch stays
    let mut c = reader(&s1, std::slice::from_ref(&s0));
    c.shows.retain(|x| !matches!(x, Shown::Read(r) if *r == s1.read));
    c.tests.retain(|x| !matches!(x, Tested::Read(r) if *r == s1.read));
    c.read_head = vec![s0.read];
    p.b.set(S, Some(c));
    assert_eq!(told_and_asked(&mut p), (1, 1), "told beside the whole open, and Head asked");
}
