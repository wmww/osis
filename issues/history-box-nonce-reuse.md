# History boxes reuse a nonce under one key
> Summary: Every history entry of one role epoch is encrypted under the same key with a zero nonce, and an epoch can have several entries: whoever holds two entries learns the XOR of their plaintexts, earlier secrets included, and can forge one.
> Priority: critical
> Tags: security, crypto, keys, keys-rethink

Read in spec and code. spec/wire.md §7 (History box): XChaCha20-Poly1305 under `kdf("history", secret)` of the epoch, nonce 24 zero bytes. Code: osis-crypto `boxes::seal_history`. An epoch gets further entries by history adds (osis-keys `history_adds`), each a different plaintext under the same key and nonce.

Who it gives anything to: a party that holds the ciphertexts without the epoch's secret. Plaintexts are mostly secrets the reader of either box would hold, so the gain is where one entry's content can be guessed or is known: a removed party knows the earlier secrets one entry carries, and may read from the XOR what another entry adds.

Fix: a random nonce per entry, sent with it. The branch `ballast-simple-keys` does this in its new history entries. If that branch does not land, fix it here. Check then that every other fixed nonce has a key used for one plaintext only (blobs, sections, symmetric boxes).
