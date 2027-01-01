# Per-delta authorship and multi-actor commits
> Summary: Allow each delta in a content commit to be authored by a different actor path or path key, instead of restricting every commit to a single author actor.
> Priority: normal
> Tags: commit, perm, engine, sync, api, spec

Currently a commit header names a single author (`Header::author`), and `Osis::write` refuses any write touching things that require different actors. `vision/abstract-model.md` (`Commit`) and `vision/crypto.md` (`Commit`) specify per-delta authorship so one commit may touch multiple things (or aspects) under different actors.

## Target
- **Per-delta author:** each delta in a content commit names its author (an actor path or path key). A commit carries one signature (or path-key signature) per **distinct** author in the commit, with a compact author index per delta when more than one author is present (zero extra overhead in the single-author case).
- **Role commits:** stay single-author (and single-thing) under the hood.
- **Partial signature verification and dedup:** a node holding only thing `T1` (authored by `A`) does not fetch `B`'s key unit for thing `T2` (authored by `B`). Verify and track signature validity per `(commit, author)` rather than deduping solely by commit ID, so if the node later adds `T2` to its closure and its stored copy had an unverified or bad `B` signature, it fetches a valid copy from a `T2` source.
- **CRDT dots:** use per-author session nonces or commit-form dots when a commit has more than one author.
- **API and privacy nudge:** core permits multi-actor commits; the API and apps avoid mixing distinct identities in one commit by default unless requested, since sharing a commit links those actors to readers of the commit.

## What to build
- Update header, signature layout, and verification (`osis-commit`, `osis-wire`, `spec/commits.md`).
- Per-part author plumbing in `osis-perm` (already judges per part), `osis-engine`, and `osis-sync` (per-`(commit, author)` verification and refetching).
- Update `osis` write API and tests (`core/osis`, `core/engine`, `core/sync`), including a hostile-relay test passing a valid `A` signature beside a bad `B` signature.
