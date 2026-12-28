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

/// Whether aspects `ais` of `h` are what carries its purge request alone, a body of its own
/// (spec/sync-judgement.md §1 Bodies).
pub fn carries_request(h: &Header, ais: &[usize]) -> bool {
    !h.kind.is_role() && !ais.is_empty() && ais.iter().all(|ai| h.aspects.get(*ai).is_some_and(|a| a.ak.as_str() == crate::retention::PURGE))
}

/// The prefix expiry of a blob of `h` whose sections list `ais` (spec/wire.md §5): when its deltas
/// end, all at one time, else it is no blob of the commit. A relay-only commit's is `relay_end`. A
/// blob of no section has none: it outlives the deltas (a lasting header, a first commit's copy
/// travelling with its record).
pub fn blob_end(h: &Header, ais: &[usize]) -> Result<Option<u64>, crate::Error> {
    let Some(first) = ais.first() else { return Ok(None) };
    if h.ephemeral == Some(crate::EphClass::Relay) {
        return Ok(Some(relay_end(h.ts.wall_ms().0)));
    }
    if !carries_request(h, ais) && ais.iter().any(|ai| carries_request(h, &[*ai])) {
        return Err(crate::Error::Invalid("a blob of a purge request and other deltas"));
    }
    let end = h.ends(*first);
    match ais.iter().all(|ai| h.ends(*ai) == end) {
        true => Ok(end),
        false => Err(crate::Error::Invalid("a blob of deltas ending at different times")),
    }
}

/// The build error of a commit that does not fit one blob.
pub const COMMIT_PAST_BLOB: &str = "the commit does not fit a blob";

/// An upper bound on the framed size of `c` as one blob (spec/sync-judgement.md §1: no size split):
/// a section per thing naming its key (its list and ciphertext heads at their widest, its thing's
/// path), an index per aspect, every delta's bytes.
pub(crate) fn blob_bound(c: &CommitBlob) -> usize {
    let h = &c.header;
    let things = h.aspects.iter().map(|a| a.tid).collect::<std::collections::BTreeSet<_>>().len().max(1);
    let fixed = 1usize.saturating_add(h.encode().len()).saturating_add(c.sigs.encoded_len()).saturating_add(head_len(things as u64));
    // in a split commit each section's `Contents` head and key list head, and each thing's path
    // key in its content and its role section (`[index, bytes]` at its widest)
    let keyed = if h.is_split() { things.saturating_mul(2 * (2 + 2 * 9 + 1 + 9 + 32)) } else { 0 };
    let section = Section { ais: Vec::new(), under: Some(osis_base::KeyId([0; 32])), nonce: [0; osis_crypto::SECTION_NONCE_LEN], ciphertext: vec![0; 16 + 9] }.encoded_len();
    let heads = h.aspects.len().saturating_add(things).saturating_mul(head_len(h.aspects.len() as u64)).saturating_add(things.saturating_mul(8));
    let parts: usize = c.parts.iter().map(part_len).fold(0, usize::saturating_add);
    osis_crypto::blob_len(PREFIX_FIXED_LEN, fixed.saturating_add(parts).saturating_add(things.saturating_mul(section)).saturating_add(heads).saturating_add(keyed))
}


/// Purge rewrite: the same header and signature without the deltas `drop` names (header-only
/// when none remain), with every path key it holds: a path is header data, kept with the header
/// (an encryption carries only its own parts' things' keys: `seal_commit`, `seal_header_only`).
pub fn rewrite(c: &CommitBlob, drop: impl Fn(usize) -> bool) -> CommitBlob {
    let parts: Vec<_> = c.parts.iter().filter(|p| !drop(p.ai)).cloned().collect();
    CommitBlob { header: c.header.clone(), sigs: c.sigs.clone(), parts, keys: c.keys.clone() }
}
