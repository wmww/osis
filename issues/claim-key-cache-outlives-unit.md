# Kept claim keys outlive the unit
> Summary: `RoleSecret::claim_keys` keeps each unit's last two asks for as long as the role secret is held, so a unit no longer asked (left, unfollowed, idle) keeps its entries, heard heads' step keys included, for the secret's whole life; a node's own account secret is held for the process life, so what is kept grows with every unit ever asked.
> Priority: normal
> Tags: engine, crypto, performance

`RoleSecret` (core/crypto/src/keys.rs) maps unit tid to the claim keys of its last two asks. Nothing removes a unit: an entry goes only when a later ask on the same unit replaces it twice, or when the secret is dropped. Holding them grants nothing beyond the secret (each is a pure function of it, the unit and a public step key), and `Engine::claimants` decides afresh at every ask which secrets are tried, so a removed holder's keys are never used. The flaw is storage held that should not be: units released here keep their entries, and the claim keys of heard step keys (otherwise held for a connection's life, `ReadCredentials`) stay until two more asks on that unit.

What is kept should be bounded by what is asked now: drop a unit's entries when this node stops asking of it (released, unfollowed), or keep them with per-unit state that already has that life. The lock is also held across the X25519 derivation, so sync threads asking of one secret (the account's) wait on each other.
