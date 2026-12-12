# Spec rules without code or test, and code rules without spec
> Summary: Per spec file, rules unbuilt, contradicted or untested, and code enforcing what no spec states, each with a line of judgement: a second implementation built from the spec would differ from ours at each.
> Priority: normal
> Tags: tests, spec, sync, engine, crdt, schema

Judgement in brackets. Line numbers drift; grep the quoted words.

## spec/history.md
- §3 the setting: `history` keep "until T and/or for D after replaced, at least one". `History::Keep { until: None, after: None }` decodes, fits and is written. [Small: refuse it at the writer, or drop "at least one".]
- Code only: a role commit's `Path` may name no purge author but the author (`path_allowed`); tracked in issues/stated-path-certificates.md. [Large.]

## spec/data-model.md
- §1 record collision: "keep the held record ... report a notification". `learn_record` (record blobs) keeps it silently; the commit path reports a `refused` (colliding record) notification. No test. [Low value: needs a 120-bit collision; consider deleting the clause.]

## spec/data-model.md: schemas
- Code only: osis-schema refuses schemas past `MAX_EXPAND` 64, `MAX_TYPE_DEPTH` 256, `MAX_INSTANCES` 10 000, `MAX_CHECK_WORK` 100 000, `MAX_NEST` 64 and `MAX_CHECK_DEPTH` (core/schema/src/schema.rs); no spec states them, so another implementation could accept a schema osis refuses. [Normal: whether a schema is valid must be the same everywhere; state the limits, or one work bound replacing them, checked against notes/arbitrary-values.md.]

## spec/validity.md, spec/links.md
- The four §5.2 Sides and §1.8 The list items below are one design job (sides, held first, the told counter-removal, the list leaving out what shortens R's span), left for its own task.
- §5.2 Held first records R trusted at the update that brings another party's seed of R, fork or not; `sides::after_update` judges only the update's forks, so a lowering that becomes a fork later (its seed void then, applying after some other change) gets no side where the spec trusts it. [Low.]
  **Rule**: Held first fires when the commits taken in between two readings bring a seed S of held lowering R and the reading before applied R; nothing requires R's trust to change the reading at that update.
  **Code**: `sides::after_update` walks `Timeline::forks()` only and `held_first` needs S in that update's `fresh`. If S is void when it arrives (its author's authority ended by another lowering), R is no fork then and nothing is recorded; when a later update makes S apply (that other lowering voided, or a user choice), R becomes a fork with no fresh seed: no side, the walk's.
  **World**: admins H, X, Y of g. Y removes X; X's backdated removal S of H (seed of H's held removal R of X) arrives at node N after R, void through Y's removal. Later Y's removal goes void (a fork Y loses at N). N: spec trusts R (H stands); code records nothing (S applies, H removed).
  **Fix shape**: judge held first per fresh remote grant-class part over every held frontier-carrying lowering it seeds (the walk's `seeds_alone` inverted), not over the update's forks; or restate the spec rule at fork detection if the simpler rule is accepted (forks take the simplest rule to build).
- §5.2 The counter-removal is told: only roles-model builds it (`countered`); `Engine::forks` lists none. [Medium: port the model's rule.]
- §5.2 "cannot stand beside" and choosing R dropping the others: unbuilt (`sides.rs` comment); "Its own" records lazily, equivalent only while that is unbuilt. [Medium/large, together; notes/perm-paths.md Read short of the spec.]
- §1.8 The list (leave out what would shorten R's span, notes/write-path.md L3): unbuilt, the frontier lists everything; so the writer refuses a removed admin's counter-removal, a writer rule no spec states (the test needs `skip_writer_rules`). [Large.]
- spec/links.md §2 Redeem, a link ended once every route refused L's claim key: unbuilt (issues/waits-on-a-designated-node.md, Ended link every source refuses). [Medium.]
- §2.7 "A part on a core aspect is invalid" (ephemeral parts): no check; a core-form ephemeral AK may not be reachable. [Unsure: delete the clause if unreachable.]
## spec/crdt.md
- §8 Absence claims a snapshot's tables name every commit its writer held with a delta on the aspect; neither Sources as specified nor the code's tables do. [Normal: settle what Absence must promise, then make Sources, Absorbed and the code agree.]
  The clause: "a commit the tables do not name left no write in the fragment, and is no commit the writer held with a delta on the aspect".
  - Sources names the own source of a held session-form commit (§8 Sources, header held, however much of the body), but no table names a held commit-form commit that left no write in the fragment and is not in Absorbed: one not applied (its delta missing), or one Absorbed leaves out (a `secrets.0` commit writing a live record the fragment leaves out).
  - The code (`held_sources` in core/engine/src/retention/snapshot.rs) lists a commit's own source only when some part of it is held as a body or leftover, not on its header alone, so it disagrees with §8 Sources too.
## spec/crypto.md, spec/sync-compaction.md
- spec/sync-compaction.md §2 Superseded parts: code adds two conditions no spec states (no superseder while the setting keeps history; none of a `Seq` or `Bag` fragment, `retention/memory.rs`). [Small: state them, or drop them if not needed.]
- spec/crypto.md §1 "Batch and single verification MUST agree": no batch verification exists. [Keep for other implementations, or drop.]

## spec/sync-store.md, spec/sync-judgement.md, spec/sync-deposits.md
- Code only: a Deposit item at a stopped store is answered 4 (`store/mod.rs`, path filtered by `unheld`); a stamped entry pulled there 1, an ephemeral one without bytes 2. [Small: state the codes, or answer 14.]

## spec/sync-opens.md, sync-set.md, sync-status.md, sync-streams.md, sync-transport.md
- Code only: a dialer closes when its Prove is answered by anything but Proved (`session.rs`). [Unsure whether stated.]

## spec/wire.md
- §11.2 Stranded "answered Ok whatever the receiver does with it": a store failure answers Error 1 so the reporter sends again. [Low: a local failure, not a judgement; state it or leave.]
- Code only: `MAX_WRITE_OPS` (1024 ops in one client write), stated in notes/client-port.md alone. [Low while the client port's ops are a note.]
- §9 `HolderKeys` takes two positions inside Stranded; notation ambiguous. [Spell Stranded out.]
## spec/keys.md
- §14 asked re-seal: the spec boxes the holder at every current epoch held, whatever box is there. `reseal_write` (core/engine/src/rotation/mod.rs) re-seals a role on an ask only where a box is missing once this node rotated in the same step (`Reseal::Asked => held(r) && (!rotated || missing(r))`). [Small: state it (the step's own rotation just boxed the holder), or drop the condition.]
- §15 When it learns it: the spec waits for a complete pass of each unit of the thing the node syncs. `lost_passed` waits on the units it opens (`opened_ids`: read, or the thing unit followed as a stub), never a unit kept in a blind store, whose pass is never noted. [Small: say "opens" in the spec if that is the rule.]
