//! Stated paths in the header and sections, what is refused of them aside (refusals.rs;
//! spec/wire.md §4 fields 1, 2; `Path`, `Paths`,
//! `Split`, `PathKey`, `Contents`; spec/crypto.md §4 Path entry).

use crate::tests::build::{content, key, purging, rng};
use crate::tests::verify::dedup;
use crate::tests::{sample_header, t};
use crate::*;
use osis_base::format::MAX_PATH_THINGS;
use osis_base::{KeyId, Tid};
use osis_crypto::Secret32;
use std::collections::BTreeMap;

fn built(b: CommitBuilder) -> CommitBlob {
    b.build(&key(), &dedup, &mut MemoryBlobs::default(), &mut rng()).unwrap().commit
}

fn one(path: Path) -> Header {
    Header { path: Paths::One(path), ..sample_header() }
}

/// The roles secret the tests seal thing `t`'s entry under.
fn roles(t: &Tid) -> Secret32 {
    Secret32::from_bytes([t.as_bytes()[0] ^ 0x5a; 32])
}

/// `content(n)` stating the split form: its first thing along `[t(2)]`, the others along
/// `[t(9), t(2)]`, purge author `t(2)`.
fn split(n: usize) -> CommitBuilder {
    let mut b = content(n);
    let things = b.aspects.iter().map(|a| a.tid).collect::<Vec<_>>();
    let each = things.iter().enumerate().map(|(i, x)| (*x, ((if i == 0 { vec![t(2)] } else { vec![t(9), t(2)] }, 0), roles(x)))).collect();
    b.split = Some(SplitWrite { author: Some(t(2)), things: each });
    b
}

fn path_len(h: &Header) -> usize {
    let mut out = Vec::new();
    h.path.put(&mut out);
    out.len()
}

// For Tess 3 (notes/path-form.md): an entry's size shows only its class: up to 4 listed things,
// up to 16, up to MAX_PATH_THINGS (each with its 32-byte key commitment), room for every hop
// marked direct (`marks`) in each, so a mark shows nothing either.
#[test]
fn entries_pad_to_their_class() {
    assert_eq!([0, 1, 4].map(|k| entry_len(k).unwrap()), [115; 3]);
    assert_eq!([5, 16].map(|k| entry_len(k).unwrap()), [309; 2]);
    assert_eq!([17, MAX_PATH_THINGS].map(|k| entry_len(k).unwrap()), [1084; 2]);
    assert_eq!(entry_len(MAX_PATH_THINGS + 1), None);
}

// spec/wire.md §4 field 2: the one path off which each thing's own
// path is read: its end one of the things, the others one hop past it; none where a thing's own
// path is not read off it, or the purge author is on no path.
#[test]
fn one_path_reads_each_things_own() {
    let (s, d, x, y) = (t(1), t(2), t(3), t(4));
    let p = |things: Vec<Tid>| Path { purge: 0, things, direct: 0 };
    // a creation with a granted mint admin: D along [D], the new thing along [D] one hop past
    let each = [(d, p(vec![d])), (x, p(vec![d]))];
    let q = Path::one_of(each.iter().map(|(a, b)| (a, b)), s, s).unwrap();
    assert_eq!(q, p(vec![d]));
    assert!(each.iter().all(|(a, b)| q.to(a) == b.to(a)));
    // the end's own path stated without it: [] for D, [D] for x
    let each = [(d, p(vec![])), (x, p(vec![d]))];
    assert_eq!(Path::one_of(each.iter().map(|(a, b)| (a, b)), s, d), Some(Path { purge: 1, things: vec![d], direct: 0 }));
    // own things: the empty path
    let each = [(x, p(vec![])), (y, p(vec![]))];
    assert_eq!(Path::one_of(each.iter().map(|(a, b)| (a, b)), s, s), Some(Path::default()));
    // an own thing and a thing minted with admin D: two paths
    let each = [(x, p(vec![])), (y, p(vec![d]))];
    assert_eq!(Path::one_of(each.iter().map(|(a, b)| (a, b)), s, s), None);
    // a purge author on no path
    let each = [(x, p(vec![d])), (y, p(vec![d]))];
    assert_eq!(Path::one_of(each.iter().map(|(a, b)| (a, b)), s, t(9)), None);
}

// spec/wire.md §4: the commit ID, and so the signature, covers `author`, `path` (a split form's
// author and entries included).
#[test]
fn author_and_path_are_signed() {
    for b in [content(1), split(2)] {
        let c = built(b);
        let k = key().verifying_key();
        verify_signature(&c.id(), &c.sigs, &k).unwrap();
        let flips: [&dyn Fn(&mut Header); 5] = [
            &|h| h.author = t(77),
            &|h| h.path = Paths::One(Path::default()),
            &|h| h.path = Paths::One(Path { purge: 0, things: vec![t(2)], direct: 0 }),
            &|h| if let Paths::Split(s) = &mut h.path { s.author = None } else { h.author = t(78) },
            &|h| if let Paths::Split(s) = &mut h.path { s.entries.swap(0, 1) } else { h.author = t(79) },
        ];
        for flip in flips {
            let mut h = c.header.clone();
            flip(&mut h);
            assert_ne!(h.id(), c.id());
            assert!(verify_signature(&h.id(), &c.sigs, &k).is_err());
        }
    }
}

// spec/wire.md §4 `Split`, `PathKey`, `Contents`; spec/crypto.md §4 Path entry: each thing's entry
// opens under `kdf("path", roles secret, blind ‖ tid)` to its own path, its purge author in the
// clear; every section carries the path keys of the things whose parts it holds, so a reader of
// any one section (a re-encryption, a copy) opens that thing's path and no other; the stored form
// keeps the keys. A copy of a commit stating one path holds one section with no keys.
#[test]
fn split_paths_open_from_the_roles_secret_and_from_every_encryption() {
    let c = built(split(3));
    let things = c.header.things();
    assert_eq!(c.header.purge_author(), t(2));
    let Paths::Split(sp) = &c.header.path else { panic!("split") };
    assert_eq!((sp.entries.len(), path_len(&c.header)), (3, 1 + 17 + 1 + 3 * (2 + 115)));
    let want = |i: usize| if i == 0 { Path::through(t(2)) } else { Path { purge: 2, things: vec![t(9), t(2)], direct: 0 } };
    for (i, x) in things.iter().enumerate() {
        let k = path_key(&roles(x), &c.header.blind, x);
        assert_eq!(c.keys.get(&i), Some(&k));
        assert_eq!(c.header.open_path(i, &k), Some(ThingPath::Known(want(i))));
        assert_eq!(c.path(x), Some(ThingPath::Known(want(i))));
        assert_eq!(c.header.open_path((i + 1) % 3, &k), None, "a key opens its own entry only");
    }
    assert_eq!(CommitBlob::decode(&c.encode()).unwrap(), c);
    assert_eq!(CommitBlob::decode_stored(&c.encode()).unwrap(), c);
    // sealed per thing; each section opened alone gives its thing's parts and path key
    let secret = |r: &Tid| Secret32::from_bytes([r.as_bytes()[0]; 32]);
    let env = seal_commit(&c, &c.header, |ai| c.header.aspects[ai].tid, |r, _| Some((secret(r), Some(KeyId([1; 32])))), &[], &mut rng()).unwrap();
    assert_eq!(env.sections.len(), 3);
    for (i, x) in things.iter().enumerate() {
        let o = env.open(|s| (c.header.aspects[s.ais[0]].tid == *x).then(|| secret(x))).unwrap();
        assert_eq!(o.commit.keys, BTreeMap::from([(i, c.keys[&i])]));
        assert_eq!(o.commit.path(x), Some(ThingPath::Known(want(i))));
        assert!(things.iter().filter(|y| *y != x).all(|y| o.commit.path(y).is_none()), "no other thing's path");
        // re-encrypted from what it opened, the sealed ones copied: the same commit again
        let again = seal_commit(&o.commit, &c.header, |ai| c.header.aspects[ai].tid, |r, _| Some((secret(r), Some(KeyId([1; 32])))), &o.sealed, &mut rng()).unwrap();
        assert_eq!(again.open(|s| Some(secret(&c.header.aspects[s.ais[0]].tid))).unwrap().commit, c);
    }
    // a copy: one section under the blob key carrying every key
    let blob = Secret32::from_bytes([3; 32]);
    let copy = seal_commit(&c, &c.header, |_| (), |_, _| Some((blob.clone(), None)), &[], &mut rng()).unwrap();
    assert_eq!(copy.sections.len(), 1);
    assert_eq!(copy.open(|_| Some(blob.clone())).unwrap().commit, c);
    // a copy of one thing's parts (the record keeps every key) carries that thing's key alone
    let first = things[0];
    let one = rewrite(&c, |ai| c.header.aspects[ai].tid != first);
    assert_eq!(one.keys, c.keys);
    let e = seal_commit(&one, &c.header, |_| (), |_, _| Some((blob.clone(), None)), &[], &mut rng()).unwrap();
    assert_eq!(e.open(|_| Some(blob.clone())).unwrap().commit.keys, BTreeMap::from([(0, c.keys[&0])]));
    let plain = built(content(3));
    let e = seal_commit(&plain, &plain.header, |_| (), |_, _| Some((blob.clone(), None)), &[], &mut rng()).unwrap();
    assert_eq!(e.sections.len(), 1);
    assert_eq!(e.open(|_| Some(blob.clone())).unwrap().commit, plain);
}

// spec/wire.md §4, spec/history.md §11 Destruction: a header-only copy of a split commit destroying
// a thing carries one section of no part holding that thing's path key, so the destroyed thing's
// judges open its path; a header-only copy of anything else has no section; a section of no part
// is bad input where the path is in the clear.
#[test]
fn a_header_only_copy_carries_the_destroyed_things_path_key() {
    let mut b = split(2);
    let gone = b.aspects[1].tid;
    purging(&mut b, vec![PurgeItem::Aspect { tid: gone, ak: osis_base::Ak::new(retention::CREATED).unwrap() }]);
    let c = built(b);
    let blob = Secret32::from_bytes([3; 32]);
    let bare = rewrite(&c, |_| true);
    assert_eq!(bare.keys, c.keys, "the purge rewrite keeps every path key: header data");
    let e = seal_header_only(&bare, &c.header, &blob, &mut rng()).unwrap();
    assert_eq!(e.sections.len(), 1);
    assert!(e.sections[0].ais.is_empty());
    let back = Envelope::decode(&e.encode()).unwrap();
    let o = back.open(|_| Some(blob.clone())).unwrap().commit;
    assert!(o.parts.is_empty());
    assert_eq!(o.keys, BTreeMap::from([(1, c.keys[&1])]), "the copy carries the destroyed thing's key alone");
    assert_eq!(o.path(&gone), Some(ThingPath::Known(Path { purge: 2, things: vec![t(9), t(2)], direct: 0 })));
    let plain = built(content(1));
    assert!(seal_header_only(&plain, &plain.header, &blob, &mut rng()).unwrap().sections.is_empty());
    let forged = Envelope { header: plain.header.clone(), sigs: plain.sigs.clone(), sections: e.sections.clone() };
    assert!(Envelope::decode(&forged.encode()).is_err(), "a section of no part beside a path in the clear");
}

// spec/wire.md §4 `Split`, `PathKey`; spec/crypto.md §4 Path entry (an entry commits to its path
// key; a reader accepts no other): the destroyed thing's entry commits to its true key `k1`, its
// ciphertext sealed under `k2` (what a ciphertext opening under two keys gives a writer:
// XChaCha20-Poly1305 commits to no key; the engine's `validity::entry_under_two_keys` builds one). Whatever
// route `k2` comes by it is no key of the entry, so two readers can never read two paths: the
// header (`open_path`, as a roles secret's key is tried), the thing's own section, a copy's
// section, a header-only copy and the stored form each hold nothing of it under `k2`; under `k1`
// the entry reads bad (its own key opens nothing), alike in every encryption, the thing's parts
// holding nothing; the other thing stands throughout.
#[test]
fn an_entry_accepts_only_the_key_it_commits_to() {
    let mut b = split(2);
    let gone = b.aspects[1].tid;
    purging(&mut b, vec![PurgeItem::Aspect { tid: gone, ak: osis_base::Ak::new(retention::CREATED).unwrap() }]);
    let c = built(b);
    let i = c.header.things().iter().position(|x| *x == gone).unwrap();
    let other = c.header.things()[1 - i];
    let (k1, k2) = (c.keys[&i], [0x77; 32]);
    let mut f = c.clone();
    if let Paths::Split(s) = &mut f.header.path {
        s.entries[i] = [key_commitment(&k1).to_vec(), Split::seal(&k2, &c.header.blind, &[t(9), t(2)], 0).unwrap()[COMMITMENT_LEN..].to_vec()].concat();
    }
    f.sigs = Sigs::signed(&f.id(), &key());
    assert_eq!(f.header.open_path(i, &k2), None, "k2 is no key of the entry");
    assert_eq!(f.header.open_path(i, &k1), Some(ThingPath::Bad), "its committed key opens nothing");
    let id = f.id();
    let blob = Secret32::from_bytes([3; 32]);
    let secret = |r: &Tid| Secret32::from_bytes([r.as_bytes()[0]; 32]);
    let theirs = |c: &CommitBlob, x: &Tid| c.parts.iter().filter(|p| c.header.aspects[p.ai].tid == *x).count();
    for (k, name) in [(k2, "k2"), (k1, "k1")] {
        let mut fk = f.clone();
        fk.keys.insert(i, k);
        assert!(CommitBlob::decode(&fk.encode()).is_err(), "{name}: the stored form");
        // the thing's own section, and a copy's section under the blob key, carrying k
        let own = seal_commit_unchecked(&fk, &secret);
        let ps: Vec<&Part> = fk.parts.iter().filter(|p| fk.header.aspects[p.ai].tid == gone).collect();
        let mut copy = own.clone();
        copy.sections.retain(|s| fk.header.aspects[s.ais[0]].tid != gone);
        copy.sections.push(Section::seal(&id, &ps, Some(&BTreeMap::from([(i, k)])), None, &blob, &mut rng()).unwrap());
        copy.sections.sort_by_key(|s| s.ais.first().copied());
        for (e, route) in [(own, "own section"), (copy, "copy")] {
            let o = e.open(|s| Some(if s.under.is_some() { secret(&fk.header.aspects[s.ais[0]].tid) } else { blob.clone() })).unwrap().commit;
            assert_eq!(theirs(&o, &gone), 0, "{name}, {route}");
            assert_eq!(o.keys.contains_key(&i), k == k1, "{name}, {route}: the key taken only where committed");
            assert_eq!(o.path(&gone), (k == k1).then_some(ThingPath::Bad), "{name}, {route}");
            assert_eq!((theirs(&o, &other), o.path(&other).is_some_and(|p| matches!(p, ThingPath::Known(_)))), (1, true), "{name}, {route}: the other thing stands");
        }
        // a header-only copy of the destroying request carrying k
        let bare = rewrite(&fk, |_| true);
        let h = seal_header_only(&bare, &fk.header, &blob, &mut rng()).unwrap();
        let o = h.open(|_| Some(blob.clone())).unwrap().commit;
        assert_eq!(o.path(&gone), (k == k1).then_some(ThingPath::Bad), "{name}, header-only copy");
    }
}

/// `c` sealed per thing with whatever keys it holds, unchecked: a forger's encryption.
fn seal_commit_unchecked(c: &CommitBlob, secret: &dyn Fn(&Tid) -> Secret32) -> Envelope {
    let id = c.id();
    let things = c.header.things();
    let mut sections: Vec<Section> = things
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let ps: Vec<&Part> = c.parts.iter().filter(|p| c.header.aspects[p.ai].tid == *x).collect();
            Section::seal(&id, &ps, Some(&BTreeMap::from([(i, c.keys[&i])])), Some(KeyId([1; 32])), &secret(x), &mut rng()).unwrap()
        })
        .collect();
    sections.sort_by_key(|s| s.ais.first().copied());
    Envelope { header: c.header.clone(), sigs: c.sigs.clone(), sections }
}

// Interim (issues/stated-path-certificates.md): the walk reads every thing a commit writes as acting
// for its one purge author, in the clear in either form, the author for index 0.
#[test]
fn interim_acting_is_the_one_purge_author() {
    let deep = Path { purge: 1, things: vec![t(2), t(4)], direct: 0 };
    for (path, author) in [(Path::default(), t(1)), (Path::through(t(2)), t(2)), (deep.clone(), t(2))] {
        for n in [1, 3] {
            let mut b = content(n);
            b.path = path.clone();
            assert_eq!(built(b).header.purge_author(), author, "{n} things");
        }
    }
    let mut b = split(2);
    b.split.as_mut().unwrap().author = None;
    b.split.as_mut().unwrap().things.values_mut().for_each(|p| p.0 = (vec![], 0));
    assert_eq!(built(b).header.purge_author(), t(1));
}

// spec/wire.md §4 `marks`: a path marking hops direct round-trips in the clear and in a split
// entry, costing nothing where no hop is marked and 2 bytes where hops below 8 are; a writer
// states none past its hops.
#[test]
fn marks_round_trip() {
    let many: Vec<_> = (0..MAX_PATH_THINGS).map(|i| osis_base::Tid::from_bytes([i as u8 + 20; 15])).collect();
    let all_hops: crate::Marks = (1 << (MAX_PATH_THINGS + 1)) - 1;
    for p in [Path { purge: 0, things: vec![], direct: 1 }, Path { purge: 1, things: vec![t(2)], direct: 0b10 }, Path { purge: 0, things: vec![t(2), t(4)], direct: 0b101 }, Path { purge: 3, things: many.clone(), direct: all_hops }, Path { purge: 0, things: many.clone(), direct: 1 << MAX_PATH_THINGS }] {
        let h = one(p.clone());
        assert_eq!(Header::decode(&h.encode()).unwrap(), h, "{p:?}");
    }
    assert_eq!(Path { purge: 0, things: vec![t(2)], direct: 0b10 }.encode().len(), Path::through(t(2)).encode().len() + 2);
    assert_eq!(crate::marks_bytes(1 << MAX_PATH_THINGS).len(), 9);
    assert!(Split::seal(&[3; 32], &[3; 16], &[t(2)], 0b100).is_err(), "a writer seals no mark past its hops");
    let mut b = content(1);
    b.path = Path { purge: 0, things: vec![t(2)], direct: 0b100 };
    assert!(matches!(b.build(&key(), &dedup, &mut MemoryBlobs::default(), &mut rng()), Err(Error::Build(_))), "a writer states no mark past its hops");
    for (listed, direct) in [(vec![], 1), (vec![t(2), t(4), t(5), t(6)], 0b11111), (many[..16].to_vec(), 1 << 16), (many.clone(), all_hops)] {
        let e = Split::seal(&[3; 32], &osis_crypto::aead::draw(&mut rng()), &listed, direct).unwrap();
        assert_eq!(Some(e.len()), entry_len(listed.len()), "a mark keeps the entry's class");
        assert_eq!(Split::open(&[3; 32], &e), Some(Some((listed, direct))));
    }
}

// spec/wire.md §4 field 2: one path serves several things only where each thing's own marks are
// its: a mark on the hop past the end (bit 1 of `[D]`) marks each thing one hop past D, and the
// end D has no such hop, so D beside a marked thing past it is no one path.
#[test]
fn one_path_carries_its_marks() {
    let (s, d) = (t(1), t(2));
    let mk = |things: Vec<Tid>, direct| Path { purge: 0, things, direct };
    let marked = mk(vec![d], 0b10);
    let each = [(t(5), marked.clone()), (t(6), marked.clone())];
    assert_eq!(Path::one_of(each.iter().map(|(a, b)| (a, b)), s, s), Some(marked.clone()));
    let mixed = [(t(5), marked.clone()), (t(6), mk(vec![d], 0))];
    assert_eq!(Path::one_of(mixed.iter().map(|(a, b)| (a, b)), s, s), None);
    let with_end = [(d, mk(vec![], 0)), (t(5), marked.clone())];
    assert_eq!(Path::one_of(with_end.iter().map(|(a, b)| (a, b)), s, s), None);
    let first_hop = [(d, mk(vec![], 1)), (t(5), mk(vec![d], 1))];
    assert_eq!(Path::one_of(first_hop.iter().map(|(a, b)| (a, b)), s, s), Some(mk(vec![d], 1)));
}
