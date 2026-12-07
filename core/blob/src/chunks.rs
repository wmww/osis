//! Large atomic values (spec/data-model.md §6): `chunk_value` decides inline or link by
//! `CHUNK_THRESHOLD` and writes the canonical bytes into a chunk tree; `read_value` reads one
//! back whole. A blob or string read as a stream walks the tree a chunk at a time (`TreeReader`;
//! osis `ValueStream`), its length from `string_head`.

use crate::Error;
use crate::tree::{LinkSource, TreeReader, TreeSink, write_tree};
use osis_base::format::{CHUNK_THRESHOLD, MAX_VALUE_DEPTH};
use osis_base::cbor::{MAJOR_BYTES, MAJOR_TEXT, head_len};
use osis_base::{ChunkParams, DecodeError, Limits, Link, Value, decode_charged, encode};
use osis_crypto::Secret32;

/// Chunking parameters: `FORMAT` on the wire; tests shrink them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LargeParams {
    pub chunk: ChunkParams,
    /// A value whose canonical encoding exceeds this many bytes is chunked; at or below, never.
    pub threshold: usize,
}

impl LargeParams {
    pub const FORMAT: LargeParams = LargeParams { chunk: ChunkParams::FORMAT, threshold: CHUNK_THRESHOLD };
}

/// Parses the canonical byte or text string head that starts a large blob or string's bytes:
/// `(major, len, head bytes)`, or `None` when `b` is too short to tell.
pub fn string_head(b: &[u8]) -> Result<Option<(u8, u64, usize)>, Error> {
    let Some(&ib) = b.first() else { return Ok(None) };
    let major = ib >> 5;
    if major != MAJOR_BYTES && major != MAJOR_TEXT {
        return Err(Error::Malformed("large value is not a byte or text string"));
    }
    let n = match ib & 31 {
        a @ 0..24 => return Ok(Some((major, u64::from(a), 1))),
        24 => 1,
        25 => 2,
        26 => 4,
        27 => 8,
        _ => return Err(Error::Malformed("string head")),
    };
    let Some(arg) = b.get(1..1 + n) else { return Ok(None) };
    let len = arg.iter().fold(0u64, |a, &x| (a << 8) | u64::from(x));
    if head_len(len) != 1 + n {
        return Err(Error::Malformed("string head not shortest"));
    }
    Ok(Some((major, len, 1 + n)))
}

/// A set element, map key or whole value: chunked iff its canonical encoding exceeds the
/// threshold. Returns what takes its place (itself, or its root link).
pub fn chunk_value(sink: &mut dyn TreeSink, params: LargeParams, v: &Value) -> Result<Value, Error> {
    let bytes = encode(v);
    if bytes.len() <= params.threshold {
        return Ok(v.clone());
    }
    Ok(Value::link(write_tree(sink, params.chunk, &bytes)?))
}

/// Reads a whole large value (set element, map key, or a value read in full) and decodes it, with
/// the bytes its decode allocated: `TooLarge` above `max_len` canonical bytes (as soon as the root
/// claims more) or past `max_len` bytes allocated (notes/decode-bounds.md: whatever the value's
/// shape, a read holds at most twice its bound), `Malformed` for a chunked value at or below the
/// threshold or nesting deeper than `room`, the levels left where its link sits (spec/data-model.md
/// §5: a link counts as the value it reads as).
pub fn read_value(root: Link, dedup: &Secret32, src: &mut dyn LinkSource, params: LargeParams, max_len: usize, room: usize) -> Result<(Value, usize), Error> {
    let mut tree = TreeReader::new(root, params.chunk.min);
    let max = u64::try_from(max_len).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    while let Some(c) = tree.next_chunk(dedup, src)? {
        // the reader checks every length against the root's total: the bytes never pass it
        if tree.total().is_some_and(|t| t > max) {
            return Err(Error::TooLarge("value"));
        }
        bytes.extend_from_slice(&c);
    }
    if bytes.len() <= params.threshold {
        return Err(Error::Malformed("chunked value at or below CHUNK_THRESHOLD"));
    }
    // the bytes are all there, so a decode too large is one past the allocation bound: the
    // reader's, not bad input
    decode_charged(&bytes, &Limits::new(room.min(MAX_VALUE_DEPTH), bytes.len()).alloc(max_len)).map_err(|e| match e {
        DecodeError::TooLarge => Error::TooLarge("value"),
        e => e.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{BlobReader, BlobWriter, Framing, HashSink, MemoryBlobs};
    use osis_base::Time;
    use osis_crypto::SeededRng;

    // min above the 64-byte gear window, so cuts are content-defined as with the format.
    const SMALL: LargeParams = LargeParams { chunk: ChunkParams { min: 64, max: 512, mask_bits: 5 }, threshold: 128 };

    fn data(n: usize, seed: u8) -> Vec<u8> {
        let mut out = vec![0u8; n];
        osis_base::hash::Hasher::new().update(&[seed, 1]).finalize_xof(&mut out);
        out
    }

    fn framing() -> Framing {
        Framing { dedup: Secret32::from_bytes([7; 32]), expiry: Some(Time(99)), class: crate::blob::Class::Durable }
    }

    fn read_back(store: &mut MemoryBlobs, f: &Framing, root: Link, max_len: usize, room: usize) -> Result<(Value, usize), Error> {
        read_value(root, &f.dedup, &mut BlobReader::new(&f.dedup, store), SMALL, max_len, room)
    }

    fn write_bytes(store: &mut MemoryBlobs, f: &Framing, rng: &mut SeededRng, d: &[u8]) -> Value {
        chunk_value(&mut BlobWriter::new(f, store, rng), SMALL, &Value::Bytes(d.to_vec())).unwrap()
    }

    // spec/data-model.md §6: above CHUNK_THRESHOLD a blob is chunked, at or below it is not;
    // the tree holds its canonical bytes; equal content gives equal root hashes, other links.
    // spec/data-model.md §6 (chunk threshold)
    #[test]
    fn threshold() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        // Head of 2 bytes: 126 payload bytes is exactly the threshold.
        for (n, large) in [(0, false), (126, false), (127, true), (1000, true)] {
            let d = data(n, 0);
            let v = write_bytes(&mut store, &f, &mut rng, &d);
            assert_eq!(matches!(v, Value::Link(_)), large, "{n}");
            assert_eq!(encode(&Value::Bytes(d.clone())).len() > SMALL.threshold, large);
            let Value::Link(l) = v else {
                assert_eq!(v, Value::Bytes(d));
                continue;
            };
            assert_eq!(read_back(&mut store, &f, *l, usize::MAX, MAX_VALUE_DEPTH).unwrap().0, Value::Bytes(d.clone()));
            let enc = encode(&Value::Bytes(d.clone())).len();
            assert!(matches!(read_back(&mut store, &f, *l, enc - 1, MAX_VALUE_DEPTH), Err(Error::TooLarge(_))), "{n}: one byte above max_len");
            let mut hs = HashSink::new(f.dedup.clone());
            let Value::Link(h) = chunk_value(&mut hs, SMALL, &Value::Bytes(d.clone())).unwrap() else { panic!() };
            assert_eq!(h.hash, l.hash);
            let Value::Link(l2) = write_bytes(&mut store, &f, &mut rng, &d) else { panic!() };
            assert_eq!(l2.hash, l.hash);
            assert_ne!(l2.blob, l.blob);
        }
        assert_eq!(chunk_value(&mut HashSink::new(f.dedup.clone()), SMALL, &Value::Int(5)).unwrap(), Value::Int(5));
    }

    // spec/data-model.md §6: a chunked value at or below the threshold is bad input.
    // spec/data-model.md §6 (chunk threshold)
    #[test]
    fn small_chunked_rejected() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        // 20 bytes; 126, exactly the threshold encoded; 127, above it
        for (n, ok) in [(20, false), (126, false), (127, true)] {
            let root = write_tree(&mut BlobWriter::new(&f, &mut store, &mut rng), SMALL.chunk, &encode(&Value::Bytes(vec![1; n]))).unwrap();
            let got = read_back(&mut store, &f, root, usize::MAX, MAX_VALUE_DEPTH).map(|x| x.0);
            assert_eq!(got.is_ok(), ok, "{n}: {got:?}");
            if !ok {
                assert_eq!(got, Err(Error::Malformed("chunked value at or below CHUNK_THRESHOLD")));
            }
        }
    }

    // spec/data-model.md §5, §6: a large blob or string's bytes start with its canonical string
    // head, which gives the payload length once enough bytes are in; any other head is bad
    // input. A text value round-trips through its tree.
    #[test]
    fn string_head_gives_the_length() {
        let head = |v: &Value| string_head(&encode(v)).unwrap().unwrap();
        assert_eq!(head(&Value::Bytes(vec![1; 5])), (MAJOR_BYTES, 5, 1));
        assert_eq!(head(&Value::Bytes(vec![1; 300])), (MAJOR_BYTES, 300, 3));
        assert_eq!(head(&Value::Str("é".repeat(40_000))), (MAJOR_TEXT, 80_000, 5));
        assert_eq!(string_head(&[]), Ok(None));
        assert_eq!(string_head(&encode(&Value::Bytes(vec![1; 300]))[..2]), Ok(None));
        assert!(string_head(&[0x59, 0x00, 0x05]).is_err(), "not shortest");
        assert!(string_head(&encode(&Value::Int(5))).is_err());
        assert!(string_head(&[0x5f]).is_err(), "indefinite length");
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        let s = Value::Str("héllo wörld ✓ 𝄞 ".repeat(40));
        let Value::Link(root) = chunk_value(&mut BlobWriter::new(&f, &mut store, &mut rng), SMALL, &s).unwrap() else { panic!() };
        assert_eq!(read_back(&mut store, &f, *root, usize::MAX, MAX_VALUE_DEPTH).unwrap().0, s);
    }

    // spec/data-model.md §5 (Depth): a large value reads only
    // within the levels left where its link sits; deeper, it is bad input (read as unreadable).
    #[test]
    fn a_large_value_reads_within_its_room() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        let v = Value::List(vec![Value::List(vec![Value::Bytes(vec![1; 300])])]);
        let Value::Link(root) = chunk_value(&mut BlobWriter::new(&f, &mut store, &mut rng), SMALL, &v).unwrap() else { panic!() };
        assert_eq!(read_back(&mut store, &f, *root, usize::MAX, 2).unwrap().0, v);
        let e = read_back(&mut store, &f, *root, usize::MAX, 1).map(|x| x.0).unwrap_err();
        assert_eq!(osis_base::Classified::class(&e), osis_base::ErrorClass::BadInput, "{e}");
    }

    // spec/wire.md §6: content hashes cover lengths, so a tree whose nodes lie about them has
    // another root hash than the honest tree of the same bytes (never equal as a value); a
    // reader rejects it, and an honest rewrite reuses its chunks but none of its nodes.
    #[test]
    fn lying_lengths() {
        struct Liar<'a, 'b>(&'a mut BlobWriter<'b>);
        impl TreeSink for Liar<'_, '_> {
            fn chunk(&mut self, b: &[u8]) -> Result<Link, osis_commit::Error> {
                self.0.chunk(b)
            }
            fn node(&mut self, level: u64, kids: &[crate::tree::Kid]) -> Result<Link, osis_commit::Error> {
                let mut k = kids.to_vec();
                if let [a, b, ..] = k.as_mut_slice() {
                    a.1 += 1;
                    b.1 -= 1;
                }
                self.0.node(level, &k)
            }
        }
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        let d = data(20_000, 0);
        let canon = encode(&Value::Bytes(d.clone()));
        let mut bw = BlobWriter::new(&f, &mut store, &mut rng);
        let liar = write_tree(&mut Liar(&mut bw), SMALL.chunk, &canon).unwrap();
        let mut hs = HashSink::new(f.dedup.clone());
        assert_ne!(write_tree(&mut hs, SMALL.chunk, &canon).unwrap().hash, liar.hash);
        assert_eq!(read_back(&mut store, &f, liar, usize::MAX, MAX_VALUE_DEPTH).map(|x| x.0), Err(Error::Malformed("tree length")));
        let (honest, written, reused) = rewrite(&mut store, &f, 15, &d, Some(liar));
        assert_ne!(honest.hash, liar.hash);
        assert!(written >= 1 && written <= hs.nodes.len() && reused as u64 >= hs.chunks, "{written} written, {reused} reused");
    }

    // spec/wire.md §12, notes/decode-bounds.md: a whole read of a writer's value holds no more
    // than its bound, whatever the shape: a list of one-byte unknown tags (the shape costing a
    // decode most per byte) fits the byte bound four times over but would decode to about 36
    // times its bytes, so it is too large; an honest blob of the same bytes reads within it
    #[test]
    fn a_value_read_whole_holds_at_most_its_bound() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let mut rng = SeededRng::from_u64(0);
        let n = 20_000;
        let mut hostile = Vec::new();
        osis_base::cbor::put_array(&mut hostile, n);
        for _ in 0..n {
            hostile.extend_from_slice(&[0xc6, 0x00]);
        }
        let max = 4 * hostile.len();
        let root = write_tree(&mut BlobWriter::new(&f, &mut store, &mut rng), SMALL.chunk, &hostile).unwrap();
        match read_back(&mut store, &f, root, max, MAX_VALUE_DEPTH) {
            Err(Error::TooLarge(_)) => {}
            Ok((Value::List(l), spent)) => panic!("read {} items holding at least {} bytes, charged {spent}, bound {max}", l.len(), l.capacity() * size_of::<Value>()),
            other => panic!("{other:?}"),
        }
        let blob = vec![7u8; hostile.len()];
        let Value::Link(l) = write_bytes(&mut store, &f, &mut rng, &blob) else { panic!() };
        let (v, spent) = read_back(&mut store, &f, *l, encode(&Value::Bytes(blob.clone())).len(), MAX_VALUE_DEPTH).unwrap();
        assert_eq!((v, spent), (Value::Bytes(blob.clone()), blob.len()));
    }

    /// Writes `d` as a blob value with `f`, reusing from the tree under `old` if given; returns
    /// the root, blobs written and blobs reused.
    fn rewrite(store: &mut MemoryBlobs, f: &Framing, seed: u64, d: &[u8], old: Option<Link>) -> (Link, usize, usize) {
        let reuse = old.map(|o| crate::tree::Reuse::index(&o, f.clone(), store, SMALL.chunk, usize::MAX).unwrap());
        let mut rng = SeededRng::from_u64(seed);
        let mut bw = match &reuse {
            Some(r) => BlobWriter::reusing(r, store, &mut rng),
            None => BlobWriter::new(f, store, &mut rng),
        };
        let Value::Link(root) = chunk_value(&mut bw, SMALL, &Value::Bytes(d.to_vec())).unwrap() else { panic!() };
        let root = *root;
        let (written, reused) = (bw.written().len(), bw.reused());
        assert_eq!(read_back(store, f, root, usize::MAX, MAX_VALUE_DEPTH).unwrap().0, Value::Bytes(d.to_vec()));
        (root, written, reused)
    }

    // spec/sync-store.md §1, notes/local-store.md: a new version reuses the current tree's blobs by
    // content hash; an insert in the middle writes O(change) new blobs.
    #[test]
    fn dedup_by_reuse() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let d = data(20_000, 0);
        let (root, n, _) = rewrite(&mut store, &f, 1, &d, None);
        let mut d2 = d.clone();
        d2.splice(10_000..10_000, *b"inserted");
        let (root2, written, reused) = rewrite(&mut store, &f, 2, &d2, Some(root));
        assert_ne!(root2.hash, root.hash);
        assert!(written <= 12, "written {written} of {n}");
        assert!(reused * 10 >= n * 9, "reused {reused} of {n}");
        // Same content again: the root itself is reused, nothing written.
        let (root3, written, _) = rewrite(&mut store, &f, 3, &d2, Some(root2));
        assert_eq!((root3, written), (root2, 0));
        // Old blobs not held (lazily fetched): written afresh.
        store.0.retain(|id, _| *id == root2.blob);
        let (_, written, reused) = rewrite(&mut store, &f, 4, &d2, Some(root2));
        assert!(reused == 0 && written > n / 2);
    }

    // spec/sync-store.md §1 Chunk reuse: a reused blob keeps its encryption unless its class is
    // another or its expiry is earlier than the new delta's.
    #[test]
    fn reencryption_rule() {
        let fr = |expiry: Option<u64>| Framing { dedup: Secret32::from_bytes([7; 32]), expiry: expiry.map(Time), class: crate::blob::Class::Durable };
        let base = fr(Some(100));
        let d = data(5_000, 0);
        let cases = [(fr(Some(100)), true), (fr(Some(50)), true), (fr(Some(101)), false), (fr(None), false), (Framing { class: crate::blob::Class::Ephemeral, ..fr(Some(100)) }, false)];
        for (i, (f2, keep)) in cases.into_iter().enumerate() {
            let mut store = MemoryBlobs::default();
            let (root, n, _) = rewrite(&mut store, &base, 1, &d, None);
            let (root2, written, reused) = rewrite(&mut store, &f2, 2, &d, Some(root));
            if keep {
                assert_eq!((root2, written), (root, 0), "case {i}");
            } else {
                assert_eq!((written, reused), (n, 0), "case {i}");
                let p = crate::blob::Prefix::parse(&store.0[&root2.blob]).unwrap();
                assert_eq!(p.expiry(), f2.expiry, "case {i}");
            }
        }
    }

    // spec/data-model.md §5, spec/sync-store.md §1: a written link carries its blob's prefix salt; a
    // link whose salt the blob's prefix does not bear is never reused (the reuser copies links
    // verbatim), its blob written afresh.
    #[test]
    fn link_carries_salt_and_reuse_checks_it() {
        let f = framing();
        let mut store = MemoryBlobs::default();
        let d = data(20_000, 0);
        let (root, n, _) = rewrite(&mut store, &f, 1, &d, None);
        let p = crate::blob::Prefix::parse(&store.0[&root.blob]).unwrap();
        assert_eq!(root.salt, *p.salt());
        assert_eq!(rewrite(&mut store, &f, 2, &d, Some(root)).0, root, "an honest link is reused");
        let forged = Link { salt: [9; 16], ..root };
        let (again, written, reused) = rewrite(&mut store, &f, 3, &d, Some(forged));
        assert_ne!(again.blob, root.blob);
        assert!(written >= 1 && written < n && reused > 0, "the root afresh, the honest links below it reused: {written} of {n}");
    }
}
