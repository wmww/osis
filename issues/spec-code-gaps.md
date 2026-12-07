# Spec rules without code or test, and code rules without spec
> Summary: Per spec file, rules unbuilt, contradicted or untested, and code enforcing what no spec states, each with a line of judgement: a second implementation built from the spec would differ from ours at each.
> Priority: normal
> Tags: tests, spec, sync, engine, crdt, schema

Judgement in brackets. Line numbers drift; grep the quoted words.

## spec/history.md
- §3 the setting: `history` keep "until T and/or for D after replaced, at least one". `History::Keep { until: None, after: None }` decodes, fits and is written. [Small: refuse it at the writer, or drop "at least one".]
- Code only: a role commit's `Path` may name no purge author but the author (`path_allowed`); tracked in issues/stated-path-certificates.md. [Large.]

## spec/data-model.md
- §1 record collision: "keep the held record ... report a diagnostic". `learn_record` (record blobs) keeps it silently; the commit path reports `CollidingRecord`. No test. [Low value: needs a 120-bit collision; consider deleting the diagnostic clause.]

## spec/data-model.md: schemas
- Code only: osis-schema refuses schemas past `MAX_EXPAND` 64, `MAX_TYPE_DEPTH` 256, `MAX_INSTANCES` 10 000, `MAX_CHECK_WORK` 100 000, `MAX_NEST` 64 and `MAX_CHECK_DEPTH` (core/schema/src/schema.rs); no spec states them, so another implementation could accept a schema osis refuses. [Normal: whether a schema is valid must be the same everywhere; state the limits, or one work bound replacing them, checked against notes/arbitrary-values.md.]

## spec/validity.md, spec/links.md
- The three §5.2 Sides and §1.8 The list items below are one design job (sides, the told counter-removal, the list leaving out what moves R's end earlier), left for its own task.
- §5.2 The counter-removal is told: only roles-model builds it (`countered`); `Engine::disputes` lists none. [Medium: port the model's rule.]
- §5.2 "cannot stand beside" and choosing R dropping the others: unbuilt (`sides.rs` comment); "Its own" records lazily, equivalent only while that is unbuilt. [Medium/large, together; notes/perm-paths.md Read short of the spec.]
- §1.8 The list (leave out what moves R's end earlier): unbuilt, the frontier lists everything; so the writer refuses a removed admin's counter-removal, a writer rule no spec states (the test needs `skip_writer_rules`). [Large.]
- spec/links.md §2 Redeem, a link ended once every route refused L's claim key: unbuilt (issues/ended-holder-untold.md). [Medium.]
- §2.7 "A part on a core aspect is invalid" (ephemeral parts): no check; a core-form ephemeral AK may not be reachable. [Unsure: delete the clause if unreachable.]
## spec/crypto.md, spec/sync-compaction.md
- spec/sync-compaction.md §2 Superseded parts: code adds two conditions no spec states (no superseder while the setting keeps history; none of a `Seq` or `Bag` fragment, `retention/memory.rs`). [Small: state them, or drop them if not needed.]
- spec/crypto.md §1 "Batch and single verification MUST agree": no batch verification exists. [Keep for other implementations, or drop.]
- spec/sync-hostile.md §1 "One test pass in flight per peer": "test pass" is defined nowhere. [Reword to opens' term.]

## spec/sync-store.md, spec/sync-judgement.md, spec/sync-deposits.md
- spec/sync-store.md §6; Register "in its sync set": code takes Registers for a unit left and waiting to stop (`path.rs` checks only `Unread`). [Small; decide which, likely the spec: S is kept while it waits.]
- Code only: a Deposit item at a stopped store is answered 4 (`store/mod.rs`, path filtered by `unheld`); a stamped entry pulled there 1, an ephemeral one without bytes 2. [Small: state the codes, or answer 14.]

## spec/sync-opens.md, sync-set.md, sync-status.md, sync-streams.md, sync-transport.md
- Code only: a dialer closes when its Prove is answered by anything but Proved (`session.rs`). [Unsure whether stated.]

## spec/wire.md
- §11.2 Stranded "answered Ok whatever the receiver does with it": a store failure answers Error 1 so the reporter sends again. [Low: a local failure, not a judgement; state it or leave.]
- Code only: `MAX_WRITE_OPS` (1024 ops in one client write), stated in notes/client-port.md alone. [Low while the client port's ops are a note.]
- §9 `HolderKeys` takes two positions inside Stranded; notation ambiguous. [Spell Stranded out.]
