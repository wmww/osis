# Sync faults the retired random sync tests found
> Summary: Untraced sync faults shrunk from the retired random differential and sims, each a script: two hand worlds in osis-sync `reference.rs` still failing (a paired node with no role on its account after a failed write; a reader reading a write after a node removal unlike the reference), a storm under loss beside a peer holding every request, and a third world (a caught-up reader lacking must-hold bodies) that passes at 0894d30ba4, to re-enable.
> Priority: normal
> Tags: sync, engine, tests

Each `reference.rs` test is a script on `world_of(0, 2, 3)` checked at quiet by the harness's quiet checks and `history::check` (`reference::holds_on`). They are faces of issues/diverged-while-held.md. Replay one: `cargo test -p osis-sync --test it -- --ignored --exact reference::<name>`.

## A caught-up reader lacks a must-hold body
`reference::a_caught_up_reader_holds_every_must_hold_body`: node 1 makes thing 0 readable by the public and pairs node 3; after a run it gives node 0's account read, node 3 rotates, node 1 lowers node 0's account to sync and powers off; node 0 then holds thing 0 by a strong. Failed the quiet check (harness/mod.rs `unreached_must_holds`): "must-hold bodies a caught-up reader lacks at quiet"; passes at 0894d30ba4 (fix not identified): re-enable it, and drop this section. Earlier faces of this class were a Fetch answered nothing while its member was outdated (fixed) and a position taken while a stub outlives the raise to read (issues/diverged-while-held.md, A position taken under the old class of S).

## A paired node holding no role on its account
`reference::a_paired_node_whose_write_failed_holds_its_role`: node 1 pairs node 3, whose device fails its 13th write (`Disk(3, 13, Fail)`). Fails the quiet check (harness/mod.rs `pairs_entered`): "node 3, paired by node 1, holds no role on its account at quiet". Not traced; a pairing step whose write failed is apparently never taken again.

## A node reads a thing unlike the reference
`reference::a_reader_reads_a_write_after_a_node_removal_as_the_reference`: node 0 makes thing 0, node 1 (another account) holds it by a strong, node 0 gives the public read; after a run node 0 removes node 2 from its account and writes thing 0. Fails `history::check`: "node 1 reads thing 0 unlike the reference" (it lacks the write its account's twin reads). Not traced.

## A storm under loss beside a peer holding every request
A sync `World` of three accounts storms under loss with dup and delay while node 2 holds every request open: node 0 made about 14,800 deliveries in one run. Found by the sync sims (now gone). The script, on an `oracle_world(seed, 3, 3)` with `w.cap = STORM_CAP`: `New(0)`, `Grant(0, 0, 1, Gives::Writes)`, `Grant(0, 0, 2, Gives::Syncs)`, `Run`, then `w.lie(2, Some(Lie::Hold))`, `Lossy(Loss { drop: 100, dup: 100, delay: 300, delay_ms: 5000 })`, `Write(0, 0)`, `Run`, `Write(1, 0)`, `Run`. It stormed at seed 29 in the last run, node 0 stepping most with no wake set and nothing in flight at the panic (`storm: past the cap of 15000 deliveries`, harness/mod.rs). Whether a seed storms moves with any byte change: play the script in a scratch test over several `oracle_world` seeds (notes/sync-test-harness.md, Scripts, shrinking, replay), then trace the loop by hand (notes/test-harnesses.md, Storms and oracle fixes): print the two rules undoing each other at node 0. The fix gets a hand-written test of the trigger.

## Lost messages
A grep over every message sent once (pushes and requests in osis-sync) for state counted done on send found none; a test or Hit of a sharing point lost with its connection was such state until `Opens::release` re-marked it (spec/sync-opens.md §5 Re-marking). The opens' pushes (Units, HeadMoved) are statements acknowledged by their answers and stated again at the next take past what was acknowledged (spec/sync-opens.md §3 Statements); stream positions move on the peer's Applied; stranded reports and deposits count on their answers; a refusal mark lifted on serving is lifted by the event being served again (spec/sync-streams.md §4 Refused).

## Writes gone alike under a cover that turned invalid
Its cause and shape: issues/covered-drop-final.md.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed, at a full-size seed of the differential at 78d1462a33 (store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`); not reached since. An engine invariant break until shown otherwise; `tools/bin-at 78d1462a33` builds the binary that reached it.
