//! Regression tests from the osis-commit review (spec/wire.md §4, §6; spec/commits.md §2, spec/history.md §1).

use crate::tests::Fitted;
use crate::tests::{sample_header, t};
use crate::tests::verify::sec;
use crate::*;
use osis_base::{Ak, Link};
use std::mem::size_of;
use osis_crypto::{link_hash, link_tree_hash};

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
        (ListField::Aspects, array(n / 94, |i| [&[0x89][..], &tid(i), &crate::tests::EPOCH_BYTES, &[0x63, b'a', b'.', b'0', 1, 2, 1, 0x80], &id(0), &[0x80]].concat())),
        (ListField::Purge, array(n / 21, |i| [&[0x82][..], &tid(i), &[0x63, b'a', b'.', b'0']].concat())),
    ];
    for (f, bytes) in lists {
        let mut h = linked_as(f, &bytes, &d, &mut m);
        h.resolve(&mut m, &d).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        assert!(held(&h) <= 6 * bytes.len(), "{f:?}: {} for {}", held(&h), bytes.len());
    }
}

const CHUNK_THRESHOLD_PLUS: usize = osis_base::format::CHUNK_THRESHOLD + 1;

// spec/wire.md §4: an inline list is at most CHUNK_THRESHOLD bytes (a header this node stored is
// read without that check), a linked one above.
#[test]
fn lists_go_by_their_size() {
    let mut h = sample_header();
    h.aspects[0].expires = None;
    let at = |i: usize| osis_base::Tid::from_bytes([(i % 251) as u8, (i / 251) as u8, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7]);
    h.aspects = (0..3000).map(|i| AspectEntry { tid: at(i), ..h.aspects[0].clone() }).collect();
    h.aspects.sort_by(|a, b| crate::header::aspect_order(&a.tid, a.ak.as_str()).cmp(&crate::header::aspect_order(&b.tid, b.ak.as_str())));
    let h = h.fitted();
    let inline = h.encode();
    assert!(inline.len() > CHUNK_THRESHOLD_PLUS);
    assert!(matches!(Header::decode(&inline), Err(Error::Malformed("inline list above CHUNK_THRESHOLD"))));
    assert_eq!(Header::decode_stored(&inline).unwrap(), h);

    // purge items of 21 bytes and the last one longer: a list of the threshold exactly
    let n = (CHUNK_THRESHOLD_PLUS - 4) / 21;
    let item = |i: usize| PurgeItem::Aspect { tid: at(i), ak: Ak::new(if i < n - 1 { "a.0".into() } else { format!("{}.0", "a".repeat(1 + (CHUNK_THRESHOLD_PLUS - 4) % 21)) }).unwrap() };
    let mut h = sample_header();
    h.aspects[0].expires = None;
    h.purge = (0..n).map(item).collect();
    h.purge.sort_by_key(crate::header::purge_bytes);
    assert_eq!(h.list_bytes(ListField::Purge).unwrap().len(), CHUNK_THRESHOLD_PLUS - 1);
    Header::decode(&h.encode()).unwrap();

    let d = sec(0xd0, &t(2));
    let mut m = MemoryBlobs::default();
    let mut h = linked_as(ListField::Purge, &[0; CHUNK_THRESHOLD_PLUS - 1], &d, &mut m);
    assert!(matches!(h.resolve(&mut m, &d), Err(Error::Malformed("linked list at or below CHUNK_THRESHOLD"))));
}
