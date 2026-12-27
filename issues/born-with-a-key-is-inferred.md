# Whether a thing was born with a key of its own is inferred from a part others can write
> Summary: A node holds no derived keys of a thing where a valid commit carries the thing's record beside a `keys.0` part. Any writer can sign one later, so what was written under derived keys may be lost to whoever is granted after.
> Priority: normal
> Tags: security, engine

`State::derived_keys` (core/engine/src/keys/read.rs) gives none for a thing "whose first commit made it a key of its own". It takes for that any held commit with the thing's `created.0` and a valid `keys.0` part. `created.0` is valid whoever signs it, as often as they like (spec/validity.md §2.6).

By reading, not run: a writer of a derived thing D (spec/keys.md §2) signs D's record again with a key record that counts. Each node then holds no derived key of D: no history entry carries them (`State::earlier_keys`), and one granted later opens nothing written before. Revoking the writer does not heal it, as the part stays valid.

The awkward design: "was D ever derived" is a fact of how D was minted, and nothing fixed in D says it. Dropping the question instead makes each thing born with a key owe sealed keys for derived keys nobody wrote under. Direction: a fact only the minting can state (the creation record), or history owed only for derived keys a held section names.
