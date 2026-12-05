# Derived admin epochs are guarded as if they had a public key
> Summary: With per-blob delete keys gone, an admin epoch publishes no key, so a derived admin secret is a hardened kdf output like read and sync; spec/crypto.md §4 still keeps derived admin epochs from holders outside M (May derive at admin, Boxed, the random admin rotation at an admin grant outside M) for a scalar that no longer exists.
> Priority: normal
> Tags: crypto, engine, spec

- The guard's reason (spec/crypto.md §4 May derive, Boxed: "a holder outside M would recover M's scalar") held only for the admin epoch's additive delete key. Write keeps it (its write key is additive).
- Dropping it: a derived admin epoch is boxed to outside holders as read and sync are; an admin grant outside M needs no random admin rotation; May derive's admin clause goes. Checked: nothing in spec/ but §4 names an admin public key.
- Not done in the purge build (scope); code: `rotation::key_mint_admin`, May derive in osis-keys/engine.
