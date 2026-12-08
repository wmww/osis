//! Regression tests from the osis-commit review (spec/wire.md §4, §6; spec/commits.md §2, spec/history.md §1).

use crate::tests::Fitted;
use crate::tests::{sample_header, t, ts};
use crate::tests::validate::role_header;
use crate::tests::verify::sec;
use crate::*;
use osis_base::{Ak, CommitId, Link};
use std::mem::size_of;
use osis_crypto::{link_hash, link_tree_hash};
use osis_schema::{AspectDefaults, PurgeBy};

// spec/wire.md §6, through `read_list` (tree.rs `reader_bounds` has the reader's
// own bounds): a short chunk repeated (so not final) is bad input, one of CHUNK_MIN is not;
// the output bound is exact.
#[test]
fn list_reader_bounds() {
    let d = sec(0xd0, &t(2));
    let mut m = MemoryBlobs::default();
    let none = Prefix { salt: [0; 16], expiry: None };
    let chunk = vec![7u8; 1024];
    let (cid, _) = m.put(&none, &chunk).unwrap();
    let cl = Link { hash: link_hash(&d, &chunk), blob: cid, suite: 1, key: [0; 32], salt: [0; 16] };
    let min = vec![0u8; osis_base::format::CHUNK_MIN];
    let (mid, _) = m.put(&Prefix { salt: [3; 16], ..none }, &min).unwrap();
    let ml = Link { hash: link_hash(&d, &min), blob: mid, suite: 1, key: [0; 32], salt: [0; 16] };
    let mut root = |kids: &[(Link, u64)], salt: u8| {
        let (nid, _) = m.put(&Prefix { salt: [salt; 16], ..none }, &crate::tree::node_plaintext(1, kids).unwrap()).unwrap();
        let hashes: Vec<_> = kids.iter().map(|(l, n)| (l.hash, *n)).collect();
        Link { hash: link_tree_hash(&d, 1, &hashes), blob: nid, suite: 1, key: [0; 32], salt: [0; 16] }
    };
    let repeated = root(&vec![(cl, 1024); 512], 1);
    let single = root(&[(cl, 1024)], 2);
    // repeated links are legal: a non-final chunk of exactly CHUNK_MIN passes
    let mins = root(&[(ml, min.len() as u64); 4], 4);
    assert!(matches!(read_list(&repeated, &d, &mut m, MAX_LIST_BYTES), Err(Error::Malformed(_))));
    assert_eq!(read_list(&single, &d, &mut m, 1024).unwrap(), chunk);
    assert!(matches!(read_list(&single, &d, &mut m, 1023), Err(Error::TooLarge(_))));
    assert_eq!(read_list(&mins, &d, &mut m, MAX_LIST_BYTES).unwrap().len(), 4 * min.len());
}

// spec/history.md §11 Destruction, §9: `created.0` is `admin` and no fixed retention, so its
// commit may expire (with its record).
#[test]
fn created_may_expire() {
    let mut h = sample_header();
    h.aspects[0].ak = Ak::new("created.0").unwrap();
    h.aspects[0].purge_by = PurgeBy::Admin;
    h.expires = Some(h.ts.wall_ms().0 + 1);
    h.validate().unwrap();
}

// spec/commits.md §2: a snapshot never carries `created.0` (one minting); `retention^.0` is
// snapshotted like any aspect.
#[test]
fn snapshot_never_carries_record() {
    let mut h = sample_header();
    let a = &mut h.aspects[0];
    a.ak = Ak::new("created.0").unwrap();
    a.lo = 0;
    a.hi = 0;
    h.expires = None;
    h.kind = Kind::ContentSnapshot;
    h.form = Form::Commit;
    assert!(h.validate().unwrap_err().to_string().contains("without own writes"));
}

// spec/wire.md §1: integers in structures stay below 2^63; an oversized schema default expiry
// is refused rather than clamped.
#[test]
fn expiry_range() {
    let d = AspectDefaults { purge_by: PurgeBy::default(), expires: Some(u64::MAX - 5) };
    assert!(retention::write_expires("app:x.0", ts(10), Some(&d), None).is_err());
    assert!(retention::write_expires("app:x.0", ts(10), None, Some(FOREVER + 1)).is_err());
    let mut h = sample_header();
    h.expires = Some(FOREVER + 1);
    assert!(h.validate().is_err());
}

/// Links `bytes` as list `f` of a header holding nothing else.
fn linked_as(f: ListField, bytes: &[u8], d: &osis_crypto::Secret32, m: &mut MemoryBlobs) -> Header {
    let mut h = sample_header();
    (h.aspects, h.purge, h.frontier) = (vec![], vec![], None);
    let mut salt = 0u64;
    let link = write_list(bytes, &h.list_secret_for(d, &|g| g == f), m, &mut || {
        salt += 1;
        let mut s = [0; 16];
        s[..8].copy_from_slice(&salt.to_be_bytes());
        Prefix { salt: s, expiry: None }
    })
    .unwrap();
    h.links.set(f, Some(link));
    h
}

fn array(n: usize, item: impl Fn(usize) -> Vec<u8>) -> Vec<u8> {
    let mut b = Vec::new();
    osis_base::cbor::head(&mut b, 4, n as u64);
    (0..n).for_each(|i| b.extend(item(i)));
    b
}

fn peak_mib() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    s.lines().find(|l| l.starts_with("VmHWM"))?.split_whitespace().nth(1)?.parse::<u64>().ok().map(|k| k / 1024)
}

// spec/sync.md §2 Bounded input, peer input never costs unbounded memory: a list of the wrong shape is refused
// before its items are built. 8 MiB of one-entry maps peak at 6.5 GB as a whole-value decode. VmHWM
// (no counting allocator, unsafe is forbidden) is the process's, and another test beside this one could
// fail it or hide a rise, so the check runs in a process of its own.
#[test]
fn hostile_list_refused_by_shape() {
    const ALONE: &str = "OSIS_COMMIT_PEAK_ALONE";
    if std::env::var_os(ALONE).is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::review::hostile_list_refused_by_shape", "--nocapture"])
            .env(ALONE, "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && text.contains("1 passed"), "{text}{}", String::from_utf8_lossy(&out.stderr));
        return;
    }
    let d = sec(0xd0, &t(2));
    let mut m = MemoryBlobs::default();
    let n = 8 << 20;
    let maps = array(n / 3, |_| vec![0xa1, 0, 0]);
    let mut in_frontier = vec![0xa1, 0];
    in_frontier.extend(&maps);
    let mut in_set = vec![0xa1, 0];
    osis_base::cbor::head(&mut in_set, 6, osis_base::format::TAG_SET);
    in_set.extend(&maps);
    let cases = [(ListField::Aspects, &maps), (ListField::Purge, &maps), (ListField::Frontier, &maps), (ListField::Frontier, &in_frontier), (ListField::Frontier, &in_set)];
    let headers: Vec<_> = cases.map(|(f, bytes)| (f, linked_as(f, bytes, &d, &mut m))).into();
    let start = peak_mib();
    for (f, mut h) in headers {
        assert!(h.resolve(&mut m, &d).is_err(), "{f:?}");
        if let (Some(a), Some(b)) = (start, peak_mib()) {
            assert!(b - a < 64, "{f:?}: {a} to {b} MiB");
        }
    }
}

/// What a resolved header's lists hold on the heap.
fn held(h: &Header) -> usize {
    let ak = |a: &Ak| a.as_str().len();
    h.aspects.capacity() * size_of::<AspectEntry>() + h.aspects.iter().map(|a| ak(&a.ak)).sum::<usize>()
        + h.purge.capacity() * size_of::<PurgeItem>() + h.purge.iter().map(|p| ak(p.ak())).sum::<usize>()
}

// The same, for lists of the right shape: what an item costs is bounded by what its bytes pay, at the
// fewest bytes an item can take.
#[test]
fn list_items_cost_at_most_their_bytes_times_six() {
    let d = sec(0xd0, &t(2));
    let mut m = MemoryBlobs::default();
    let n = 1 << 18;
    let tid = |i: usize| {
        let mut b = vec![0x4f];
        b.extend(&(i as u64).to_be_bytes());
        b.extend([0; 7]);
        b
    };
    let id = |i: usize| {
        let mut b = vec![0x58, 32];
        b.extend(&(i as u64).to_be_bytes());
        b.extend([0; 24]);
        b
    };
    let lists = [
        (ListField::Aspects, array(n / 94, |i| [&[0x88][..], &tid(i), &crate::tests::EPOCH_BYTES, &[0x63, b'a', b'.', b'0', 1, 2, 1], &id(0), &[0x80]].concat())),
        (ListField::Purge, array(n / 21, |i| [&[0x82][..], &tid(i), &[0x63, b'a', b'.', b'0']].concat())),
    ];
    for (f, bytes) in lists {
        let mut h = linked_as(f, &bytes, &d, &mut m);
        h.resolve(&mut m, &d).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        assert!(held(&h) <= 6 * bytes.len(), "{f:?}: {} for {}", held(&h), bytes.len());
    }
}

const CHUNK_THRESHOLD_PLUS: usize = osis_base::format::CHUNK_THRESHOLD + 1;

// spec/wire.md §4: a list's items are sorted and distinct, so a chunk link repeated (a small blob
// for a list of any length) is refused at its first repeat; so is a frontier out of order or of any
// shape but `{0: set<32-byte ID>}`.
#[test]
fn list_items_ascend_and_frontier_shape() {
    let d = sec(0xd0, &t(2));
    let mut m = MemoryBlobs::default();
    let item = |i: usize| {
        let mut b = vec![0x82, 0x4f];
        b.extend(&(i as u64).to_be_bytes());
        b.extend([0; 7]);
        b.extend([0x63, b'a', b'.', b'0']);
        b
    };
    let n = (CHUNK_THRESHOLD_PLUS + 100) / 21;
    let ok = array(n, item);
    let mut h = linked_as(ListField::Purge, &ok, &d, &mut m);
    h.resolve(&mut m, &d).unwrap();
    assert_eq!(h.purge.len(), n);
    let again = array(n, |i| item(i.min(n - 2)));
    let mut h = linked_as(ListField::Purge, &again, &d, &mut m);
    assert!(matches!(h.resolve(&mut m, &d), Err(Error::Malformed("list items not sorted and distinct"))));

    let frontier = |n: usize, id: &dyn Fn(usize) -> usize, extra: &[u8]| {
        let mut b = vec![0xa1 + u8::from(!extra.is_empty()), 0];
        osis_base::cbor::head(&mut b, 6, osis_base::format::TAG_SET);
        b.extend(array(n, |i| {
            let mut x = vec![0x58, 32];
            x.extend(&(id(i) as u64).to_be_bytes());
            x.extend([0; 24]);
            x
        }));
        b.extend(extra);
        b
    };
    let n = (CHUNK_THRESHOLD_PLUS + 100) / 34;
    let good = frontier(n, &|i| i, &[]);
    let mut h = linked_as(ListField::Frontier, &good, &d, &mut m);
    h.resolve(&mut m, &d).unwrap();
    assert_eq!(h.list_bytes(ListField::Frontier).unwrap(), good);
    for bad in [frontier(n, &|i| i.min(n - 2), &[]), frontier(n, &|i| n - i, &[]), frontier(n, &|i| i, &[1, 0])] {
        let mut h = linked_as(ListField::Frontier, &bad, &d, &mut m);
        assert!(h.resolve(&mut m, &d).is_err());
    }
}

// spec/wire.md §4 field 12: an inline frontier is exactly `{0: set<32-byte ID>}` too; any other
// value there is bad input (never a lowering without a frontier).
#[test]
fn an_inline_frontier_is_exact() {
    let mut h = role_header("roles.0");
    h.frontier = Some(std::sync::Arc::from([CommitId([3; 32])]));
    let good = h.encode();
    assert_eq!(Header::decode(&good).unwrap().frontier, h.frontier);
    let mut inline = Vec::new();
    put_frontier(&mut inline, &[CommitId([3; 32])]);
    let at = good.windows(inline.len()).position(|w| w == inline.as_slice()).unwrap();
    for other in [vec![0x05], vec![0xa1, 0x00, 0x80], vec![0xa1, 0x01, 0xd9, 0x01, 0x02, 0x80]] {
        let bad = [&good[..at], &other[..], &good[at + inline.len()..]].concat();
        let e = Header::decode(&bad).unwrap_err();
        assert_eq!(osis_base::Classified::class(&e), osis_base::ErrorClass::BadInput, "{e}");
    }
}

// spec/wire.md §4: an aspect list holds each [tid, ak] once, in one group per thing (a linked list
// is read without the canonical re-encode a header gets); an inline list is at most
// CHUNK_THRESHOLD bytes (a header this node stored is read without that check), a linked one above.
#[test]
fn list_entries_distinct_and_sized() {
    let entry = |ak: &[u8]| [ak, &[1, 2, 2, 0x58, 32][..], &[3; 32], &[0x80]].concat();
    let group = |tid: u8, aks: &[&[u8]]| [&[0x80 + 2 + 6 * aks.len() as u8, 0x4f][..], &[tid; 15], &crate::tests::EPOCH_BYTES, &aks.iter().flat_map(|a| entry(a)).collect::<Vec<_>>()].concat();
    let list = |groups: &[Vec<u8>]| [&[0x80 + groups.len() as u8][..], &groups.concat()].concat();
    let read = |b: &[u8]| sample_header().read_list(ListField::Aspects, b);
    let (a, b): (&[u8], &[u8]) = (&[0x63, b'a', b'.', b'0'], &[0x63, b'b', b'.', b'0']);
    read(&list(&[group(1, &[a, b]), group(2, &[a])])).unwrap();
    assert!(matches!(read(&list(&[group(1, &[a, a])])), Err(Error::Malformed(_))), "one aspect twice");
    assert!(matches!(read(&list(&[group(1, &[a]), group(1, &[b])])), Err(Error::Malformed(_))), "two groups of one thing");

    let mut h = sample_header();
    h.expires = None;
    let at = |i: usize| osis_base::Tid::from_bytes([(i % 251) as u8, (i / 251) as u8, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7]);
    h.aspects = (0..3000).map(|i| AspectEntry { tid: at(i), ..h.aspects[0].clone() }).collect();
    h.aspects.sort_by(|a, b| crate::header::aspect_order(&a.tid, a.ak.as_str()).cmp(&crate::header::aspect_order(&b.tid, b.ak.as_str())));
    let h = h.fitted();
    let inline = h.encode();
    assert!(inline.len() > CHUNK_THRESHOLD_PLUS);
    assert!(matches!(Header::decode(&inline), Err(Error::Malformed("inline list above CHUNK_THRESHOLD"))));
    assert_eq!(Header::decode_stored(&inline).unwrap(), h);

    let d = sec(0xd0, &t(2));
    let mut m = MemoryBlobs::default();
    let mut h = linked_as(ListField::Purge, &[0; CHUNK_THRESHOLD_PLUS - 1], &d, &mut m);
    assert!(matches!(h.resolve(&mut m, &d), Err(Error::Malformed("linked list at or below CHUNK_THRESHOLD"))));
}

// A read by shape takes exactly what the whole-value decode took: inline lists go by it too, so every
// list of a built commit passes both ways, and a tree node of another shape is refused.
#[test]
fn node_by_shape() {
    let d = sec(0xd0, &t(2));
    let ca = Link { hash: link_hash(&d, b"x"), blob: osis_base::BlobId([1; 32]), suite: 1, key: [2; 32], salt: [0; 16] };
    let good = crate::tree::node_plaintext(1, &[(ca, 1), (ca, 1)]).unwrap();
    assert_eq!(crate::tree::parse_node(&good).unwrap(), (1, vec![(ca, 1), (ca, 1)]));
    let mut long = good.clone();
    long.push(0);
    assert!(crate::tree::parse_node(&long).is_err());
    let maps = [&[0x83, 1, 0x9a][..], &(1u32 << 20).to_be_bytes(), &[0xa1, 0, 0].repeat(1 << 20)].concat();
    assert!(crate::tree::parse_node(&maps).is_err());
}

// Forms a read by shape must refuse as `osis_base::decode` does, or the bytes would not be the header's:
// map keys out of order or repeated, heads not the shortest, indefinite or impossible lengths.
#[test]
fn list_forms_refused() {
    let aspect = |lo: &[u8], by: &[u8], ak: &[u8]| {
        let mut b = vec![0x81, 0x88, 0x4f];
        b.extend([1; 15]);
        b.extend(crate::tests::EPOCH_BYTES);
        b.extend(ak);
        b.extend(lo);
        b.push(2);
        b.extend(by);
        b.extend([0x58, 32]);
        b.extend([3; 32]);
        b.push(0x80);
        b
    };
    let read = |f: ListField, b: &[u8]| {
        let mut h = sample_header();
        h.read_list(f, b)
    };
    let name: &[u8] = &[0x63, b'a', b'.', b'0'];
    for by in [&[1][..], &[2], &[3]] {
        read(ListField::Aspects, &aspect(&[1], by, name)).unwrap();
    }
    for by in [&[0][..], &[4], &[0x18, 1], &[0x20], &[0x82, 2, 0], &[0x81, 2]] {
        assert!(read(ListField::Aspects, &aspect(&[1], by, name)).is_err(), "{by:02x?}");
    }
    for lo in [&[0x18, 1][..], &[0x19, 0, 1], &[0x1b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], &[0x20]] {
        assert!(read(ListField::Aspects, &aspect(lo, &[2], name)).is_err(), "{lo:02x?}");
    }
    assert!(read(ListField::Aspects, &aspect(&[1], &[2], &[0x63, 0xff, 0xff, 0xff])).is_err());
    let good = aspect(&[1], &[2], name);
    read(ListField::Aspects, &good).unwrap();
    let mut trailing = good.clone();
    trailing.push(0);
    assert!(read(ListField::Aspects, &trailing).is_err());
    for count in [&[0x9f][..], &[0x9b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], &[0x9a, 0xff, 0xff, 0xff, 0xff], &[0x98, 1]] {
        assert!(read(ListField::Aspects, &[count, &good[1..]].concat()).is_err(), "{count:02x?}");
    }

    let id = [&[0x58, 32][..], &[4; 32]].concat();
    let tag = |t: Vec<u8>| [&[0xa1, 0][..], &t, &[0x81], &id].concat();
    let shortest = |t| {
        let mut b = Vec::new();
        osis_base::cbor::head(&mut b, 6, t);
        b
    };
    read(ListField::Frontier, &tag(shortest(osis_base::format::TAG_SET))).unwrap();
    assert!(read(ListField::Frontier, &tag([&[0xdb][..], &osis_base::format::TAG_SET.to_be_bytes()].concat())).is_err());
    assert!(read(ListField::Frontier, &tag(shortest(osis_base::format::TAG_SET + 1))).is_err());
}
