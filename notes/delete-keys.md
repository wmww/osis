# Delete keys
> Summary: Why the engine lists and checks level-1 and level-3 delete keys as it does (spec/crypto.md §7; `sync_ids::steps`): a key is right iff a held step places it; listed from the head the base's `sync.0` records (else the step keys `keys.0` publishes); checked per (commit, thing) against any base up the record chain; a wrong key is unjudgeable, never invalid; `sync.0` rides with the role parts; page links framed, chunks not; test helpers.

**Principle: a key is right iff a step places it, from what is held.** A level-1 key is the delete key and a level-3 key the write key of a step on a path from a root that a thing up the delta's record chain records, each step recorded by a valid `sync.0` write stamped before the commit. No secret is read and nothing is remembered: every node holding the same writes places the same keys.

## Listing (`CommitSecrets::key`, `Core::listed_step`)
- The base's step is the deepest placed step (its head). A commit making a thing independent lists its former base's keys; a commit minting with a key lists its own root (First steps).
- **A step is placed from the first write recording it** (`steps::earliest_stamp`): read from a later duplicate's stamp, a writer's own step would count as recorded after its next commit, which then waits miskeyed for good.
- **A writer recording no step** (a fire from outside, a link redeemer's join) lists the step keys in the base's `keys.0`, written with the step at the same stamp, so a later commit listing them is right.
- **No held secret is read**: a rotation's keyset is written before the step registering it, so a key a held secret derives may be one no step bears yet, and a commit listing it would be unjudgeable for good. Rejected: counting a key from its keyset's stamp (a commit's verdict could hang on a `sync.0` write whose validity hangs on that commit: two fixpoints).

## Checking (`Core::wrong_keys`, `Indexes::miskeyed`, `Indexes::steps`)
- **Per (commit, thing)**, not per commit: a node holding one thing's evidence cannot judge the keys a commit lists for another, so "invalid whole" would differ between nodes.
- **Any base up the chain**: derived-era content lists the former base's step, and so does a writer that has not received the commit making the thing independent; the nearest base alone would invalidate every write such a writer makes offline.
- **Not right is unjudgeable, never invalid** (spec/commits.md §4 Unjudgeable): a node cannot tell a wrong key from a step whose `sync.0` write it lacks. Judged invalid, a content header arriving before its thing's `sync.0` would be forgotten for good. A miskeyed received part waits under Pending storage, charged to its source's bounds, woken when a base's placed steps move; a held one reads invalid and is judged again (`Core::rekey`) when the steps, a record up the chain, or held epochs move.
- **The steps ride with the role parts**: `sync.0` is sealed in the roles section, so whoever opens a thing's role parts opens the steps that judge them. With `sync.0` in the content section, a link's redeemer would hold K's other role parts and no step, and every key of K would read as wrong.
- Placed steps are derived from the `sync.0` state at every write of it and persisted (`node/steps`); a rebuild derives them again and the index check compares.
- A sealed fire lists the step keys of the `keys.0` its sender holds. The `step` field needs admin like `sync.0`, so a writer's junk step keys are invalid and change no fire.

## Links (spec/crypto.md §7 Page links)
- **Pages** are framed by their delta alone (exactly its keys, one commitment group), so honest ones always pass and failing is bad by itself. One group because a Delete needs a signature per group.
- **Chunks are not checked against the delta**: a delta names links it did not frame (a removal's hash-only link, lent list items, a snapshot's carried values, reused chunks), and a reader cannot tell named from introduced. A chunk's framing is its writer's, like its bytes; a new write reusing it re-encrypts it unless it bears the new delta's framing (`Framing::keeps`). Left: a lowered writer keeps deleting such a chunk at stores (issues/lowered-writer-deletes-at-stores.md).
- **A header list's chunks** carry an empty group: a header list lives and dies with its header. Rejected: the author's level-2 key (not in the header where the author is no purge author, so no decoder could check it).

## Tests
Hand-built commits take their secrets from `Engine::hand_secrets(records)` (`HandSecrets`: the keys the engine asked lists, made up where it lists none; `all_made_up()` for a forger). Engine `it` tests build them with `common::forged_write` and seal with `common::seal` or `seal_with`. A hand-built commit is stamped after the write recording the step it lists.
