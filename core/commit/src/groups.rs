//! Prefix inputs of a commit blob (its expiry, spec/wire.md §5), the
//! purge rewrite and the whole-commit size check (spec/history.md §8; spec/sync-judgement.md §1).

use crate::blob::{CommitBlob, Section, part_len};
use crate::header::Header;
use osis_base::cbor::head_len;
use osis_base::format::{MAX_DRIFT_MS, PREFIX_FIXED_LEN};

/// The end of the replay window of a relay-only commit at wall ms `ts`, its blob's expiry
/// (spec/wire.md §5, spec/sync-compaction.md §2 Delivered once): `ts + MAX_DRIFT`; at or past it the
/// commit is dropped.
pub fn relay_end(ts: u64) -> u64 {
    ts.saturating_add(MAX_DRIFT_MS)
}

/// The prefix expiry of a blob of `h` whose sections list `ais` (spec/wire.md §5): when its deltas
/// end, all at one time, else it is no blob of the commit. A relay-only commit's is `relay_end`. A
/// blob of no section has none: it outlives the deltas (a lasting header, a minting's copy
/// travelling with its record).
pub fn blob_end(h: &Header, ais: &[usize]) -> Result<Option<u64>, crate::Error> {
    let Some(first) = ais.first() else { return Ok(None) };
    if h.ephemeral == Some(crate::EphClass::Relay) {
        return Ok(Some(relay_end(h.ts.wall_ms().0)));
    }
    let end = h.ends(*first);
    match ais.iter().all(|ai| h.ends(*ai) == end) {
        true => Ok(end),
        false => Err(crate::Error::Invalid("a blob of deltas ending at different times")),
    }
}

/// The least claim block (spec/wire.md §5): its sync key, count, two claims and signature.
const MIN_CLAIM_BLOCK: usize = 32 + 2 + 2 * (32 + osis_crypto::W_LEN) + 64;

/// The build error of a commit that does not fit one blob.
pub const COMMIT_PAST_BLOB: &str = "the commit does not fit a blob";

/// An upper bound on the framed size of `c` as one blob (spec/sync-judgement.md §1: no size split):
/// a section per thing with the deepest derivation chain (its list and ciphertext heads at their
/// widest, its thing's path), an index per aspect, every delta's bytes.
pub(crate) fn blob_bound(c: &CommitBlob) -> usize {
    let h = &c.header;
    let things = h.aspects.iter().map(|a| a.tid).collect::<std::collections::BTreeSet<_>>().len().max(1);
    let fixed = 1usize.saturating_add(h.encode().len()).saturating_add(c.sigs.encoded_len()).saturating_add(head_len(things as u64));
    // in a split commit each section's `Contents` head and key list head, and each thing's path
    // key in its content and its role section (`[index, bytes]` at its widest)
    let keyed = if h.is_split() { things.saturating_mul(2 * (2 + 2 * 9 + 1 + 9 + 32)) } else { 0 };
    let section = Section { ais: Vec::new(), chain: vec![osis_base::Tid::from_bytes([0; 15]); osis_base::format::MAX_CHAIN_DEPTH], nonce: [0; osis_crypto::SECTION_NONCE_LEN], ciphertext: vec![0; 16 + 9] }.encoded_len();
    let heads = h.aspects.len().saturating_add(things).saturating_mul(head_len(h.aspects.len() as u64)).saturating_add(things.saturating_mul(8));
    let parts: usize = c.parts.iter().map(part_len).fold(0, usize::saturating_add);
    // the claim-block count byte, and per thing its role parts are on the least block (two
    // entries); the entries of the holders a block carries past that are its encryption's
    // (spec/sync-store.md §3: counted where it is framed)
    let roles = h.aspects.iter().filter(|a| osis_schema::core_types::under_roles(a.ak.as_str())).map(|a| a.tid).collect::<std::collections::BTreeSet<_>>().len();
    let blocks = 1usize.saturating_add(roles.saturating_mul(MIN_CLAIM_BLOCK));
    let prefix = PREFIX_FIXED_LEN.saturating_add(blocks);
    osis_crypto::blob_len(prefix, fixed.saturating_add(parts).saturating_add(things.saturating_mul(section)).saturating_add(heads).saturating_add(keyed))
}


/// Purge rewrite: the same header and signature without the deltas `drop` names (header-only
/// when none remain), with every path key it holds: a path is header data, kept with the header
/// (an encryption carries only its own parts' things' keys: `seal_commit`, `seal_header_only`).
pub fn rewrite(c: &CommitBlob, drop: impl Fn(usize) -> bool) -> CommitBlob {
    let parts: Vec<_> = c.parts.iter().filter(|p| !drop(p.ai)).cloned().collect();
    CommitBlob { header: c.header.clone(), sigs: c.sigs.clone(), parts, keys: c.keys.clone() }
}
