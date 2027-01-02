# Security tests
> Summary: The forensic attack that defines "forensically clean", what it does not cover, where negative tests live, and what security reviews found sound and not.

## Forensic attack
`osis_store::attack` and `Engine::forensic` define "forensically clean" (spec/crypto.md, Deleted stays deleted). The attacker has the keys the current store tree yields, every data key and roles secret the node holds now, and every row and blob the device was ever given (`MemoryBackend::record_history`). To a fixpoint every 32 bytes of anything recovered opens whatever it is a key of. The attack tries none where it does not fit: in debug builds osis-crypto notes what opens each ciphertext the process seals (`osis_crypto::opener`), and a row nothing is noted of fails it.
- A test needs a recording device before the write (`World::record` in the osis world, `w.record = true` before nodes are added in osis-sync's).
- What should have been shredded may be covered for by a shred beside it: notes/local-store.md, Shred semantics.
- A map key's keyed index hash is worth an extra needle: content markers miss it.
- **Not covered**: keys inside a blob stored in clear, secrets derivable only from dropped ones, process memory and swap, and redb beyond a grep of the file (`file_backend_holds_no_plaintext`).
- **Not a way to make it cheaper**: attacking only rows written after the subject arrived (an older row can hold a key that opens a later one), or joining the evidence of several crash points (forks of one device draw the same keys, so it finds falsely).

## Negative tests
- Store refusals: core/sync/tests/it/store.rs. Hostile peers: core/sync/tests/it (scripted peers and `harness/lies.rs`). Decoder limits: osis-proto tests/it/limits.rs. Role commits and keys: osis-engine `attack`, `keys::hostile`, `history::hostile`; osis-perm `honest`. QUIC mutual authentication: osis-transport `quic::tests`, by hand.

## Security reviews
**Crypto** was reviewed and found sound: signature domains, seals, history entries, wraps and blob keys, wiped payloads, file modes.

**The rules on roles and replaced keys are not sound**: four rounds of attack (`attack*.rs` in osis-engine, osis-perm, osis-sync and libs/account) found faults of their design, which is why they are rebuilt (issues/simplify-successions.md, issues/design-pass.md). What a step gives away was attacked with them: what a stranger, a contact or a store learns.

Invariants worth knowing before changing that code, each tested:
- Secrets from seals not yet judged are for reading only until an applied, valid seal carries them. Every getter used to encrypt skips them.
- A reader's may-grant grant may neither write seals others use nor lower, change or exceed grants.
- A register write at the root of `keys.0` or `secrets.0` is refused.
- What a lowering lists is trusted from its author.

**osis-sync's hostile-peer rules** (spec/sync.md §2) are tested per module and by a hostile node (notes/test-harnesses.md, A hostile node). Nobody has read the crate whole as an attacker.
