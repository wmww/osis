# Security tests
> Summary: The forensic attack that defines "forensically clean", what it does not cover, where negative tests live, and what past security reviews found sound.

## Forensic attack
`osis_store::attack` and `Engine::forensic` define "forensically clean" (spec/crypto.md, Deleted stays deleted). The attacker has the keys the current store tree yields, every read secret the node holds now, and every row and blob the device was ever given (`MemoryBackend::record_history`). To a fixpoint it tries every random-looking 32 bytes of anything recovered as a key on everything else. The result is exact, not sampled: its shortcuts are checked against trying every key.
- A test needs a recording device before the write (`World::record` in the osis world, `w.record = true` before nodes are added in osis-sync's).
- A map key's keyed index hash is worth an extra needle: content markers miss it.
- **Not covered**: keys inside a blob stored in clear, secrets derivable only from dropped ones, process memory and swap, and redb beyond a grep of the file (`file_backend_holds_no_plaintext`). Sync's gaps: issues/sync-tests-owed.md.
- **Not a way to make it cheaper**: attacking only rows written after the subject arrived (an older row can hold a key that opens a later one), or joining the evidence of several crash points (forks of one device draw the same keys, so it finds falsely).

## Negative tests
- Store refusals: core/sync/tests/it/store.rs. Hostile peers: core/sync/tests/it (scripted peers and `harness/lies.rs`). Decoder limits: osis-proto tests/it/limits.rs. Role commits and keys: osis-engine `keys::withheld`, `keys::swapped`, `history::hostile`. QUIC mutual authentication: osis-transport `quic::tests`, by hand.
- What a blob's length or a blind store's device gives away is mostly untested (issues/sync-tests-owed.md).

## Security reviews
**Crypto, keys, perm and the role flows** were reviewed and found sound: signature domains, sealed keys, history entries, wraps and blob keys, wiped payloads, file modes. Invariants worth knowing before changing them, each tested:
- Secrets from sealed keys not yet judged are for reading only until an applied, valid sealed key carries them. Every getter used to encrypt skips them.
- A reader's may-grant grant may neither write sealed keys others use nor lower, change or exceed grants.
- A register write at the root of `keys.0` or `secrets.0` is refused.
- What a lowering lists is trusted from its author.

**osis-sync has had no security review.** Its hostile-peer rules (spec/sync.md §2) are tested per module.
