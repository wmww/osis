//! The rows of a store file (`pager`): their names, how each is sealed and padded (notes/local-store.md, Row padding), and what the
//! tree, top, journal and pointer rows hold.

use crate::Error;
use crate::backend::{Backend, WriteBatch};
use crate::codec::{R, W};
use osis_base::BlobId;
use osis_crypto::aead::{self, NONCE_LEN, TAG_LEN};
use osis_crypto::{CryptoRng, Secret32, Zeroizing, padme};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The pointer: the rotation and version of the top that landed last.
pub(crate) const ROW_R: &[u8] = b"r";
/// The pointer that a landing which erases is to leave, until it has.
pub(crate) const ROW_P: &[u8] = b"p";
pub(crate) const JOURNAL: u8 = b'j';
/// Journal index of a rotation's final record (spill records count up from 0).
pub(crate) const FINAL: u32 = u32::MAX;

pub(crate) fn unit_row(part: u8, slot: u64, ver: u64) -> Vec<u8> {
    W::new().u8(b'u').u8(part).u64(slot).u64(ver).take()
}
pub(crate) fn node_row(part: u8, level: u32, idx: u64, ver: u64) -> Vec<u8> {
    W::new().u8(b'n').u8(part).u8(level as u8).u64(idx).u64(ver).take()
}
pub(crate) fn top_row(ver: u64) -> Vec<u8> {
    W::new().u8(b't').u64(ver).take()
}
pub(crate) fn journal_row(ver: u64, k: u32) -> Vec<u8> {
    W::new().u8(JOURNAL).u64(ver).u32(k).take()
}

/// A child of a tree node: the key and version of its row.
#[derive(Clone)]
pub(crate) struct Entry {
    pub key: Secret32,
    pub ver: u64,
}

/// A node of the key tree: its children present, by index.
#[derive(Clone, Default)]
pub(crate) struct Node {
    pub entries: BTreeMap<u32, Entry>,
}

impl Node {
    /// Its encoded length: sized up front, a buffer holding keys is never reallocated (a
    /// reallocation frees a copy unwiped).
    pub fn len(&self) -> usize {
        4 + self.entries.len() * (4 + 32 + 8)
    }
    pub fn encode(&self, w: &mut W) {
        w.u32(self.entries.len() as u32);
        for (i, e) in &self.entries {
            w.u32(*i).raw(e.key.expose()).u64(e.ver);
        }
    }
    pub fn decode(r: &mut R, arity: u32) -> Result<Node, Error> {
        let n = r.u32()?;
        let mut entries = BTreeMap::new();
        for _ in 0..n {
            let i = r.u32()?;
            let key = Secret32::from_bytes(r.array()?);
            let ver = r.u64()?;
            if i >= arity || entries.insert(i, Entry { key, ver }).is_some() {
                return Err(Error::Corrupt("tree node"));
            }
        }
        Ok(Node { entries })
    }
}

/// A part's state kept in the top row, beside its top node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Meta {
    pub next_slot: u64,
    /// Slot of the catalog table's root page.
    pub catalog: u64,
    /// This open of the store has drawn its node log incarnation (nodelog.rs). Never encoded, so
    /// false after every open; carried in the transaction like the rest, so a transaction that
    /// draws and aborts, suspended or not, leaves it undrawn.
    pub log_drawn: bool,
}

/// The top row: the file's shape and next version, then each part's meta and top node.
pub(crate) struct Tops {
    pub arity: u32,
    pub page_max: u32,
    pub next_ver: u64,
    pub parts: Vec<(Meta, Arc<Node>)>,
}

impl Tops {
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        let len = 3 * 4 + 8 + self.parts.iter().map(|(_, n)| 2 * 8 + n.len()).sum::<usize>();
        let mut w = W(Vec::with_capacity(len));
        w.u32(self.arity).u32(self.page_max).u64(self.next_ver).u32(self.parts.len() as u32);
        for (m, n) in &self.parts {
            w.u64(m.next_slot).u64(m.catalog);
            n.encode(&mut w);
        }
        debug_assert_eq!(w.0.len(), len);
        Zeroizing::new(w.0)
    }
    pub fn decode(b: &[u8]) -> Result<Tops, Error> {
        let mut r = R::new(b);
        let (arity, page_max, next_ver) = (r.u32()?, r.u32()?, r.u64()?);
        let parts = (0..r.u32()?).map(|_| {
            let meta = Meta { next_slot: r.u64()?, catalog: r.u64()?, log_drawn: false };
            Ok((meta, Arc::new(Node::decode(&mut r, arity)?)))
        }).collect::<Result<Vec<_>, Error>>()?;
        r.end()?;
        Ok(Tops { arity, page_max, next_ver, parts })
    }
}

/// Least padded plaintext of a unit row (class M): units below it all show this one length, so
/// a small page's version lengths say nothing; Padmé's class width reaches 32 bytes here. 0:
/// small units leak their length to within Padmé's few bytes; infinity: every unit this big.
const UNIT_MIN: usize = 512;

/// Padded plaintext length of a row: Padmé of `len + 1` (spec/wire.md §5), units at least
/// `UNIT_MIN`. Tree, top and journal rows hold keys and row names only: their lengths count
/// entries, which the row names show anyway.
fn padded_len(row: &[u8], len: usize) -> usize {
    let p = padme(len.saturating_add(1));
    if row.first() == Some(&b'u') { p.max(UNIT_MIN) } else { p }
}

/// `nonce || AEAD(key, AD row, plaintext || 0x80 || zeros)` up to `padded_len`.
pub(crate) fn seal(key: &Secret32, row: &[u8], plaintext: &[u8], rng: &mut dyn CryptoRng) -> Result<Vec<u8>, Error> {
    let len = NONCE_LEN + padded_len(row, plaintext.len());
    // `nonce || padded plaintext`, sealed in place: once sealed it holds no plaintext, so unlike
    // a padded copy it needs no wipe (`Zeroizing` byte by byte was half of a seal's work)
    let mut out = Vec::with_capacity(len + TAG_LEN);
    out.extend_from_slice(&[0; NONCE_LEN]);
    out.extend_from_slice(plaintext);
    out.push(0x80);
    out.resize(len, 0);
    match aead::seal_drawn(key.expose(), row, &mut out, rng) {
        Ok(()) => Ok(out),
        Err(_) => {
            drop(Zeroizing::new(out));
            Err(Error::Misuse("unit too large"))
        }
    }
}

/// Opens and unpads a row; the padded length must be `padded_len`'s.
pub(crate) fn open(key: &Secret32, row: &[u8], value: &[u8]) -> Result<Vec<u8>, Error> {
    let (nonce, ct) = value.split_first_chunk::<NONCE_LEN>().ok_or(Error::Corrupt("row"))?;
    let mut plain = aead::open(key.expose(), nonce, row, ct).map_err(|_| Error::Corrupt("row decryption"))?;
    let end = plain.iter().rposition(|&b| b != 0).ok_or(Error::Corrupt("row padding"))?;
    if plain.get(end) != Some(&0x80) || padded_len(row, end) != plain.len() {
        return Err(Error::Corrupt("row padding"));
    }
    plain.truncate(end);
    Ok(plain)
}

/// A journal record: rows and blobs a transaction wrote (deleted on rollback) and, for the
/// final record, rows and blobs to delete once committed.
#[derive(Default)]
pub(crate) struct Journal {
    pub new_rows: Vec<Vec<u8>>,
    pub new_blobs: Vec<BlobId>,
    pub old_rows: Vec<Vec<u8>>,
    pub old_blobs: Vec<BlobId>,
}

impl Journal {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = W::new();
        for list in [&self.new_rows, &self.old_rows] {
            w.u32(list.len() as u32);
            for r in list {
                w.bytes(r);
            }
        }
        for list in [&self.new_blobs, &self.old_blobs] {
            w.u32(list.len() as u32);
            for b in list {
                w.raw(&b.0);
            }
        }
        w.0
    }
    pub fn decode(b: &[u8]) -> Result<Journal, Error> {
        let mut r = R::new(b);
        let rows = |r: &mut R| -> Result<Vec<Vec<u8>>, Error> { (0..r.u32()?).map(|_| r.bytes().map(<[u8]>::to_vec)).collect() };
        let new_rows = rows(&mut r)?;
        let old_rows = rows(&mut r)?;
        let blobs = |r: &mut R| -> Result<Vec<BlobId>, Error> { (0..r.u32()?).map(|_| r.array().map(BlobId)).collect() };
        let new_blobs = blobs(&mut r)?;
        let old_blobs = blobs(&mut r)?;
        r.end()?;
        Ok(Journal { new_rows, new_blobs, old_rows, old_blobs })
    }

    /// Adds to `batch` the deletes that settle this record: what its transaction superseded
    /// once committed (`committed`), else what it wrote.
    pub fn settle(&self, committed: bool, batch: &mut WriteBatch) {
        let (rows, blobs) = if committed { (&self.old_rows, &self.old_blobs) } else { (&self.new_rows, &self.new_blobs) };
        rows.iter().for_each(|r| batch.delete(r.clone()));
        blobs.iter().for_each(|b| batch.delete_blob(*b));
    }
}

/// Deletes what the journal records under `prefix` say was written, and the records.
pub(crate) fn rollback(backend: &mut dyn Backend, prefix: &[u8]) -> Result<(), Error> {
    loop {
        let journals = backend.scan_prefix(prefix, 256)?;
        if journals.is_empty() {
            return Ok(());
        }
        let mut batch = WriteBatch::new();
        for (k, v) in journals {
            Journal::decode(&v)?.settle(false, &mut batch);
            batch.delete(k);
        }
        backend.commit(batch)?;
    }
}

pub(crate) fn pointer(rotation: u64, ver: u64) -> Vec<u8> {
    W::new().u64(rotation).u64(ver).take()
}
pub(crate) fn read_pointer(b: &[u8]) -> Result<(u64, u64), Error> {
    let mut r = R::new(b);
    let p = (r.u64()?, r.u64()?);
    r.end()?;
    Ok(p)
}

/// Opens a stored row under `key`. Shredding tests only.
pub(crate) fn forensic_open(row: &[u8], value: &[u8], key: &[u8; 32]) -> Option<Vec<u8>> {
    open(&Secret32::from_bytes(*key), row, value).ok()
}

/// Whether a row is stored in the clear: the pointers `r`, `p` and journals `j`. Shredding
/// tests only.
pub(crate) fn forensic_clear_row(row: &[u8]) -> bool {
    row == ROW_R || row == ROW_P || row.first() == Some(&JOURNAL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_crypto::SeededRng;

    // A key-tree node naming a child past its arity is corrupt, as is one naming a child twice.
    #[test]
    fn a_node_child_past_its_arity_is_corrupt() {
        let node = |i: &[u32]| {
            let mut w = W(Vec::new());
            w.u32(i.len() as u32);
            for i in i {
                w.u32(*i).raw(&[0; 32]).u64(1);
            }
            Node::decode(&mut R::new(&w.0), 4).map(|n| n.entries.len())
        };
        assert_eq!(node(&[0, 3]).ok(), Some(2));
        assert!(matches!(node(&[4]), Err(Error::Corrupt(_))) && matches!(node(&[1, 1]), Err(Error::Corrupt(_))));
    }

    // spec/wire.md §5 (Padding: Padmé), notes/local-store.md: a row is `nonce || AEAD(padded
    // plaintext)` under a fresh nonce: the same row and plaintext sealed twice share no nonce and
    // no ciphertext, and neither holds the plaintext.
    #[test]
    fn a_row_seals_under_a_fresh_nonce() {
        let mut rng = SeededRng::from_u64(1);
        let key = Secret32::random(&mut rng);
        let (row, pt) = (b"u row".as_slice(), [7u8; 40]);
        let (a, b) = (seal(&key, row, &pt, &mut rng).unwrap(), seal(&key, row, &pt, &mut rng).unwrap());
        assert_ne!(a[..NONCE_LEN], b[..NONCE_LEN], "a nonce used twice");
        assert_ne!(a[NONCE_LEN..], b[NONCE_LEN..]);
        for v in [&a, &b] {
            assert!(!v.windows(pt.len()).any(|w| w == pt), "the row holds its plaintext");
            assert_eq!(v.len(), NONCE_LEN + padded_len(row, pt.len()) + TAG_LEN);
            assert_eq!(open(&key, row, v).unwrap(), pt);
        }
    }

    // spec/history.md §8: dropping destroys every local copy, no fingerprint left; spec/wire.md §5:
    // Padmé; notes/local-store.md, Row padding: a row's length shows only its Padmé class, at least `UNIT_MIN` for units, and
    // the plaintext round-trips at every length around the class boundaries.
    #[test]
    fn row_lengths_show_only_the_class() {
        let key = Secret32::from_bytes([7; 32]);
        let mut rng = SeededRng::from_u64(0);
        let (unit, node) = (unit_row(0, 5, 9), node_row(0, 1, 3, 9));
        let sealed = |row: &[u8], len: usize, rng: &mut SeededRng| seal(&key, row, &vec![0xa5; len], rng).unwrap();
        assert_eq!(sealed(&unit, 0, &mut rng).len(), sealed(&unit, UNIT_MIN - 1, &mut rng).len(), "below the floor: one length");
        assert_eq!(sealed(&unit, 4200, &mut rng).len(), sealed(&unit, 4220, &mut rng).len(), "one class at 4 KB");
        assert!(sealed(&node, 1, &mut rng).len() < sealed(&unit, 1, &mut rng).len(), "no floor for tree nodes");
        // the class, from the rule: Padmé of the plaintext and its marker, units at least `UNIT_MIN`
        let class = |floor: usize, len: usize| padme(len + 1).max(floor);
        for (row, floor) in [(&unit, UNIT_MIN), (&node, 0)] {
            let mut lens: Vec<usize> = (0..=16).collect();
            for len in 0..9000 {
                if class(floor, len) != class(floor, len + 1) {
                    lens.extend([len, len + 1]);
                }
            }
            for len in lens {
                let plain: Vec<u8> = (0..len).map(|i| (i % 3) as u8).collect();
                let v = seal(&key, row, &plain, &mut rng).unwrap();
                assert_eq!(v.len(), NONCE_LEN + class(floor, len) + aead::TAG_LEN, "len {len}");
                assert_eq!(open(&key, row, &v).unwrap(), plain, "len {len}");
            }
        }
        // A trailing zero in the plaintext survives (the marker ends the scan).
        let v = seal(&key, &unit, &[0, 0x80, 0], &mut rng).unwrap();
        assert_eq!(open(&key, &unit, &v).unwrap(), vec![0, 0x80, 0]);
    }

    // spec/wire.md §5: `P || 0x80 || zeros`; notes/local-store.md, Row padding: open accepts only that, at exactly the class length.
    #[test]
    fn row_padding_rejects_other_shapes() {
        let key = Secret32::from_bytes([5; 32]);
        let (unit, node) = (unit_row(0, 3, 1), node_row(0, 0, 2, 1));
        let raw = |row: &[u8], padded: &[u8]| {
            let mut out = [&[0u8; NONCE_LEN][..], padded].concat();
            aead::seal_drawn(key.expose(), row, &mut out, &mut SeededRng::from_u64(1)).unwrap();
            out
        };
        let mut marker_then_byte = vec![0x80; 1];
        marker_then_byte.resize(UNIT_MIN, 0);
        marker_then_byte[UNIT_MIN - 1] = 1;
        let mut short = vec![9u8; 10];
        short.push(0x80);
        for (row, padded) in [(&unit, vec![]), (&unit, vec![0; UNIT_MIN]), (&unit, marker_then_byte), (&unit, short.clone()), (&node, vec![0x80, 0])] {
            assert_eq!(open(&key, row, &raw(row, &padded)), Err(Error::Corrupt("row padding")), "{padded:?}");
        }
        short.resize(padme(11), 0);
        assert_eq!(open(&key, &node, &raw(&node, &short)).unwrap(), vec![9; 10], "the same bytes are a valid node row");
    }
}
