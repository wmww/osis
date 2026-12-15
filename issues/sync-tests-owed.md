# Sync tests still owed
> Summary: The rebuilt sync's tests still missing: reference-graph properties with no sync world test, scenarios from the old sync's issues, API tests the rebuild dropped, simulations and scale checks; drop a line when its test lands. Also public items only their own tests use.
> Priority: normal
> Tags: sync, tests

Test conventions: notes/sync-test-harness.md (one harness, one fast test per spec rule, the differential, simulations, scale by counting work at n and 10n; long runs are release checks).

## Reference graph properties with no sync world test
Each needs a sync world (three nodes, contacts or siblings, deposits) unless it says otherwise.
- Security on a recording world (`w.record`; the old metadata and shred modules are in git at e499872aa^ core/sync/tests/it): a node keeping S in a blind store holds in clear, live or overwritten, no value, map key, content or core AK, role secret, or writer's node tid or signing key, and every blob it keeps has a Padmé length (by hand: what an attack on its whole device decrypts holds none of them but the core AKs its own things carry); a purge reaching a reader while away, and a dropped blob's wraps and key row (one unit or several), leave nothing the forensic attack recovers; a crash at every write of sync's forget (notes/test-security.md).
- Across a node removal: a reader outside the account keeps reading its writes, and the removed node's deposit under the account's unit is refused once the removal's rotation moves the head there (engine `flows::a_removed_reader_deposits_under_no_head_past_its_removal`).

## Scenarios from the old sync's issues
Each readable with `git show e1bafb8ca^:issues/<name>.md` (`refused-memory-entry-holds-label-unsettled` for the one named by unit).
- unsettled-judgment-tests: a judgement staged while a fetch is out: a blob losing as needed whose extra delta dropped as covered is not deleted by a node fetching the cover; a body killed by a write the holder lacks stays until its cover is there; a purged delta dropped as covered leaves at once without a carrier.
- must-carry-liveness: deleter and holder judge a part's liveness differently (a later write only one holds): no delete and log-again loop past the bounded once.
- freed-chunk-other-thing: a hostile writer of t1 frames a t1 node over t2's chunks; an honest writer holding that node but not the chunks drops the body, and the store keeping S in a blind store keeps t2's chunks (needs a hook delaying the writer's fetch of chosen blobs, not its Delete; tested at engine `retention::freed` and `store::a_delete_naming_a_salt_takes_only_a_blob_bearing_it`).
- chunk-of-forgotten-commit: a source showing a piece again after it was deleted through the freed set (a lost answer) gets it judged and deleted.
- reader-copy-linked-blobs: a body whose only copies are at readers comes back with its linked chunk, tree-node and page blobs.
- promote-covered-only-deposit: a deposit whose parts a held snapshot carries is not promoted (deposits' act is tested on fake facts; the engine's `promotable` answer is not).
- host-takes-inline-before-owed: a node keeping S in a blind store logs a removal before content announced after it, even when the content's bytes come inline first (spec/keys.md §13 Rotation duties).
- relink-queue-lost-at-restart, pass-sources-restart: a restart forgets no chunk repair and drops no source a removal's wait counts.
- pulled-refusal-lost: a refusal of a pulled entry lost with its connection is learned again on reconnect.
- stranded-holder-unread: a node holding a thing at sync only sends stranded reports and re-seals with no keyset it does not follow.
- listing-horizon-tests-isolation: a listing past the deletion horizon is checked with an entry the reader cannot judge (a certificate copy) deleted while it is away.
- lan-replaces-relay-flaky: a LAN route replacing a relayed connection comes up at the first announcement, not its 30 s repeat.
- Counted at n and 10n: dropping F entries past a source's delete rate sends O(F) items in all (delete-resend-past-rate); a write killing one body under purge on replace judges O(1) entries (kill-judges-unit-entries); one step flat in things held (sync-step-cost); one connection's flood of inputs delays another source by a few reads (host-hub-stall; sources a transport cannot tell apart are one source to it).
- forged-section-at-store (unopened-section-forgery): a reader's blob of a genuine commit with junk in a section a writer cannot open, planted at a store keeping S in a blind store with a lower blob ID: the store keeps the genuine blob, and a reader opening that section syncing only through the store reads the commit (needs a harness hook placing a hostile node's own entry; the rule is tested at the engine rows and the pure judgement).
- no-server-audit: its 37-row feature table again, with only nodes that sometimes reach each other (no relay, no internet, no node at a fixed address).
- Client port: tracking reads of `role_on`, `holders`, `backlinks` and `stream` follow a thing at a connected node (tracked-read-port).

## Built, untested end to end
- A record lacking its creation whose delta is not reflected stays unswept (notes/crdt.md, Hidden writes go by a sweep): no world where a record's creation is invalid at a sweep, then a re-grant makes it valid and the entry reads with the edits made into it (osis-crdt `sweep_takes_what_a_parent_reset_hid` and engine `partial_receipt_survives_compaction` cover the unit and the not-yet-received case).
- Superseded ephemeral parts end to end, by a purge (spec/sync-compaction.md §2 Superseded parts): `streams::a_superseder_falling_asks_again_for_what_it_superseded` covers a superseder turning invalid; a purged one goes through the same `memory::fell`, tested only in the engine.
- A dead expiring write is covered before its expiry (notes/ephemeral.md, Ephemeral expiry is durable expiry): B's expiring write overwrites A's on an ephemeral register, a writer's snapshot covers A's then, and every holder forgets it while B's live write stays to its expiry; no engine or world test (`expiry_covers` before T).
- HN_fallany (a snapshot arriving invalid moves the ground mark as one held valid falling does): the engine's `ground_mark`.
- `Live::fresh` (held blobs handed to `Engine::seal_body`): no World test; a mutation passing none fails no osis-sync test (the engine's `rotation::tests_reseal::facade_*` cover the contract). Cheapest found: a purge of one thing's part of a commit spanning two things, the other thing's section then logged again verbatim.

- The facade's waits (notes/sync-facade.md, Pending): a world for a refused box freed by room.
- Whether a node keeping the target in a blind store needs its own grant's grant write for the lost-access rule.
- A new node syncing a unit catching up from the stub it carries.
- Provisional verdicts (spec/commits.md §4): no world or differential where a delete or promotion on partial evidence (a lowering not yet arrived) would lose a write; `read::a_delete_resting_on_a_verdict_waits_*` and `read::a_deposit_is_promoted_only_past_a_complete_pass` test the wait on a fake ground.

- **A blind store that misbehaves**: node 2 keeping thing 0 in a blind store refuses every role entry (`Lie::RefuseRoles`), says it is full, or lies in its own log (shows what it adds as deleted, or hides it); through a removal, a rotation and a grant again, node 1 still reads every write and holds its closure (spec/sync-judgement.md §4 Role entries first, spec/sync.md §2). A sync `World` hand test per lie.
- **A device failing inside a world call**: the world's device faults fire within a network run (`World::run_failing`), never inside a call (`grant`, `write`, `set_role`): a call answering `OutcomeUnknown` may have applied, and the log would have to settle it by reading after the restart (roles from the admin, values and holds from the node). osis `api::a_write_failing_in_storage_answers_its_outcome_and_closes_the_node` covers one write alone.
- **Syncing a thing again after its release**: `growth::` checks that releasing everything returns a node's storage to a fresh node's (notes/node-closure.md, Storage owners), not that a node reached again by a strong after its release reads (values, roles, forks and their sides) what a node of the same account syncing the thing for the first time reads, per arm (`two_as_fresh` worlds). A side recorded before the release goes with its removal (spec/validity.md §5.2 Sides), so the re-synced node judges it afresh.

## Paths no test runs
- **Wanted-blob handover**: `Engine::take_wanted` and `store::Follow::settle` hand a blob sync's store holds unopened to a commit that comes to want it (a header list's chunk fetched before the node above it); without it the commit pends `WaitBlobs` for good. No default test reaches it by construction: the chunk-first order came only at some salts of the `three` fixture (`OSIS_SYNC_SALT`), where the quiet check (`wanted_blobs_in_reach`) catches the handover undone. Wanted: a constructed test reaching the order (a `Follow` over a fake ground, or a scripted peer serving the chunk first), asserting the commit applies, checked to fail with the `take_wanted` loop removed.
- Redelivery: `store::follow` opens every entry naming a blob of a commit the engine wants redelivered (`Engine::redeliver_feed`) (the engine side: `receive::junk_first_while_a_record_is_away_goes_once_it_comes`); the harness has no lie sending a junk copy.
- `rewrap` refusing a per-unit copy as a certificate of the same parts elsewhere: no fixture has two bodies holding the same parts.
- By line coverage (default tests of osis-sync, osis-engine, osis): a followed link's end and forgetting (`redeem.rs` `forget`, the ended branches of its settle); the engine-held memory blob paths of `store/cipher.rs`.

## API behaviours the rebuild's deletion left untested
Names from `git show 28641727e`; each goes through the facade.
- libs/chat across synced nodes (libs/chat/tests/it has create, edits, purge sets, cursors on hand-carried commits, a chat minted, joined by link and relayed over sync): deletes and tombstones reaching a new node; a participant kicked while offline: its late post rejected and told, then revived by its re-adding (design E, notes/chat.md Left out).
- A removed node's links: spec/links.md §4 (removed node's links) is built (a removal from S does not end a link): `Account::remove_node` (libs/account) returns S's links still working and any node of the account ends them (`links_are_the_accounts`), but no test removes a node while a link stands: the list returned non-empty, the removed node still joining through L, and nothing after `end_link`.
- Redeem grants (spec/links.md §2 Redeem): after a joiner left, a node removal, an expired delivery, a mismatched target, a stalled pull, one refusing peer (old sharing.rs `redeem_*`).
- Cross-node rules other notes list as awaiting sync tests: retention dating (notes/engine-retention-dating.md), destruction (notes/expiry-creation.md), paged scale checks (notes/engine-paged.md).

## Simulations still missing
- A rotation of the granter's account thing leaves its grant counted at a node keeping S in a blind store (sync-only-chain).
- Connections and shared-set work counted at 10^2 and 10^3 LAN nodes (every LAN announcer is dialed).
- Both ends of a connection agree on each stream join (a check that would have named refused-join causes at once).
- A refreshed ephemeral value (a cursor rewritten before its expiry) read through a node whose clock is before the old value's expiry.
- The rules old sim seeds reached with no small reproducer (member_churn, work_sets, purge_falls_churn, link_race, parts_relay, large_edits), as scenarios, never pinned.

## Scale
Sync-shaped counts at n and 10n with no test yet:
- a write's judgement flat in history at writer and reader, whatever the sources;
- a role change judging only the units it touches;
- a first sync into a blind store linear, nothing examined again;
- a reader behind by many rotations caught up flat in steps (spec/sync-opens.md §6);
- role entries growing with churn, not with the members each change boxes;
- cover work per write flat; many idle units costing nothing; a timed wait judging its unit alone;
- a chat post's cost flat in history and members; a joiner reading each pending commit a few times;
- a blind store writing a 64-entry log or delete batch in a few durable writes at any size.
- A removal's copy under a unit (notes/removal.md, Far delivery): bytes a unit stores and a reader fetches per removal at n and 10n listed commits, and that the copy leaves with the last write it judges.

## Dead public items
Public items the old sync used that only their own crate's tests call now (osis-store `log_heads`, `table_len`; osis-transport `recheck_relayed`, `relaying`): each is used by a test above or deleted.
