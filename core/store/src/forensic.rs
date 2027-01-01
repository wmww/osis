//! The forensic attack (tests, debug builds): everything an attacker holding the device recovers. It
//! is the project's definition of "forensically clean" (spec/crypto.md, Deleted stays deleted: a node
//! that deleted honestly and is compromised later yields nothing; notes/test-security.md, Forensic
//! attack).
//!
//! The attacker holds what the device yields now (the keys of the current store tree, and
//! secrets the node's code computes from it, `Evidence::secrets`), every row and blob the
//! backend was ever given (`MemoryBackend::history`, `blob_history`: storage never erases), and
//! knows how all of it opens. Until nothing new turns up it:
//! - reads every row and blob as it lies (the clear rows `r`, `p`, `j`; a blob stored in clear);
//! - takes every 32 bytes of anything it recovered as a key, and opens with it whatever that opens:
//!   a row, a blob, a wrap lying in anything recovered (as the secret it is sealed under), a section of an opened
//!   commit blob (as its key, or the secret that comes from).
//!
//! It tries no key where it does not fit: osis-crypto notes, in debug builds, what opens each
//! ciphertext it makes (`osis_crypto::openers`), so the attack looks for those alone in what it
//! recovered. A ciphertext opens under nothing else but with the chance of a forged tag.

use crate::KeyValue;
use crate::pager::{forensic_clear_row, forensic_open};
use osis_base::{BlobId, CommitId};
use osis_crypto::{Opener, Secret32, WRAP_LEN};
use osis_base::hash::Ids;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// What the attacker holds.
#[derive(Default)]
pub struct Evidence {
    /// Every key the current store tree yields (`Store::forensic_keys`).
    pub store_keys: Vec<[u8; 32]>,
    /// Secrets the node's own code computes from the device now (data keys and roles secrets).
    pub secrets: Vec<[u8; 32]>,
    /// Every row ever written (`MemoryBackend::history`).
    pub rows: Vec<KeyValue>,
    /// Every blob ever put or freed (`MemoryBackend::blob_history`).
    pub blobs: Vec<(BlobId, Option<Vec<u8>>)>,
}

impl Evidence {
    /// The store keys given and everything `backend` recorded (`record_history`).
    pub fn of(store_keys: Vec<[u8; 32]>, backend: &crate::MemoryBackend) -> Evidence {
        Evidence { store_keys, secrets: Vec::new(), rows: backend.history(), blobs: backend.blob_history() }
    }
}

/// How blobs open: the layers above the store define them (osis-blob's frame, osis-commit's
/// sections).
pub struct Ciphers {
    /// A blob's plaintext under its key.
    pub open: fn(&[u8], &[u8; 32]) -> Option<Vec<u8>>,
    pub sections: Sections,
}

/// The sealed sections of an opened commit blob, its ID and each ciphertext; none for any other plaintext.
pub type Sections = fn(&[u8]) -> Vec<(CommitId, Vec<u8>)>;

/// Where a recovered plaintext came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A row opened with a store key, or a clear one (the row's key).
    Row(Vec<u8>),
    /// A row's value as stored.
    RawRow(Vec<u8>),
    /// A blob, or a section of it, opened with a key the attack found; `wrapped`: a wrap gave the blob's.
    Blob { id: BlobId, wrapped: bool },
    /// A blob as stored.
    RawBlob(BlobId),
}

#[derive(Clone, Debug)]
pub struct Recovered {
    pub from: Source,
    pub plain: Vec<u8>,
}

/// Something sealed, not opened yet.
enum Shut<'a> {
    Row(&'a [u8], &'a [u8]),
    Blob(BlobId, &'a [u8]),
    Wrap(BlobId, [u8; WRAP_LEN]),
    Section(BlobId, CommitId, Vec<u8>),
}

/// Keys looked for, by their first 8 bytes: a lookup per byte recovered costs no hash of 32.
type Wanted = HashMap<u64, [u8; 32], Ids>;

fn first(k: &[u8]) -> u64 {
    k.first_chunk().map_or(0, |b| u64::from_le_bytes(*b))
}

/// The keys that lie in `plain` among those `wanted`.
fn keys_in<'a>(plain: &'a [u8], wanted: &'a Wanted) -> impl Iterator<Item = [u8; 32]> + 'a {
    plain.windows(32).filter_map(|w| wanted.get(&first(w)).filter(|k| *k == w).copied())
}

/// Everything the attacker recovers from `ev` (see the module doc); without `ciphers` blobs
/// are read only as stored.
#[allow(clippy::panic)]
pub fn attack(ev: &Evidence, ciphers: Option<&Ciphers>) -> Vec<Recovered> {
    let mut out: Vec<Recovered> = Vec::new();
    // what was recovered: the places of keys and wraps
    let mut plains: Vec<Recovered> = Vec::new();
    let mut shut: Vec<(Opener, Shut)> = Vec::new();
    for (row, value) in &ev.rows {
        out.push(Recovered { from: Source::RawRow(row.clone()), plain: value.clone() });
        if forensic_clear_row(row) {
            plains.push(Recovered { from: Source::Row(row.clone()), plain: value.clone() });
        } else {
            let by = osis_crypto::opener(value).unwrap_or_else(|| panic!("row {row:02x?}: sealed in another process, or not a debug build"));
            shut.push((by, Shut::Row(row, value)));
        }
    }
    let blobs: BTreeMap<BlobId, &[u8]> = ev.blobs.iter().filter_map(|(id, b)| Some((*id, b.as_deref()?))).collect();
    for (id, b) in blobs {
        out.push(Recovered { from: Source::RawBlob(id), plain: b.to_vec() });
        if ciphers.is_some() {
            shut.extend(osis_crypto::opener(b).map(|by| (by, Shut::Blob(id, b))));
        }
    }
    let mut held: HashSet<[u8; 32]> = ev.store_keys.iter().chain(&ev.secrets).copied().collect();
    let mut wrapped: BTreeSet<BlobId> = BTreeSet::new();
    let mut read = 0;
    loop {
        // the wraps in what came since the last round
        for r in plains.get(read..).unwrap_or_default() {
            for (end, by) in osis_crypto::sealed_in(&r.plain) {
                let w = by.wraps.zip(end.checked_sub(WRAP_LEN).and_then(|at| r.plain.get(at..end)?.try_into().ok()));
                shut.extend(w.map(|(id, w)| (by, Shut::Wrap(id, w))));
            }
        }
        read = plains.len();
        let wanted: Wanted = shut.iter().flat_map(|(by, _)| by.keys()).filter(|k| !held.contains(k)).map(|k| (first(&k), k)).collect();
        held.extend(plains.iter().flat_map(|r| keys_in(&r.plain, &wanted)).collect::<Vec<_>>());
        let (open, left): (Vec<_>, Vec<_>) = shut.into_iter().partition(|(by, _)| by.keys().any(|k| held.contains(&k)));
        shut = left;
        if open.is_empty() {
            break;
        }
        for (by, s) in open {
            match s {
                Shut::Row(row, value) => plains.extend(forensic_open(row, value, &by.key).map(|plain| Recovered { from: Source::Row(row.to_vec()), plain })),
                Shut::Wrap(id, w) => {
                    if let Some(k) = by.secret.and_then(|s| osis_crypto::unwrap(&Secret32::from_bytes(s), &id, &w).ok()) {
                        held.insert(*k.expose());
                        wrapped.insert(id);
                    }
                }
                Shut::Blob(id, b) => {
                    let Some((c, plain)) = ciphers.and_then(|c| Some((c, (c.open)(b, &by.key)?))) else { continue };
                    let sections = (c.sections)(&plain).into_iter().filter_map(|(commit, ct)| Some((osis_crypto::opener(&ct)?, Shut::Section(id, commit, ct))));
                    shut.extend(sections);
                    plains.push(Recovered { from: Source::Blob { id, wrapped: wrapped.contains(&id) }, plain });
                }
                Shut::Section(id, commit, ct) => {
                    let plain = osis_crypto::open_section(&commit, &Secret32::from_bytes(by.key), &ct).ok();
                    plains.extend(plain.map(|plain| Recovered { from: Source::Blob { id, wrapped: true }, plain }));
                }
            }
        }
    }
    out.extend(plains);
    out
}
