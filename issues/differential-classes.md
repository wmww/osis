# Sync faults the random differential found
> Summary: Three hand worlds in osis-sync `reference.rs`, shrunk from the retired random differential's failing seeds, each disabled on this issue: a caught-up reader lacking must-hold bodies, a paired node with no role on its account after a failed write, a reader reading a write after a node removal unlike the reference. All untraced.
> Priority: normal
> Tags: sync, engine, tests

Each test is a script on `world_of(0, 2, 3)` checked at quiet by the harness's quiet checks and `history::check` (`reference::holds_on`). They are faces of issues/diverged-while-held.md. Replay one: `cargo test -p osis-sync --test it -- --ignored --exact reference::<name>`.

## A caught-up reader lacks a must-hold body
`reference::a_caught_up_reader_holds_every_must_hold_body`: node 1 makes thing 0 readable by the public and pairs node 3; after a run it gives node 0's account read, node 3 rotates, node 1 lowers node 0's account to sync and powers off; node 0 then holds thing 0 by a strong. Fails the quiet check (harness/mod.rs `unreached_must_holds`): "must-hold bodies a caught-up reader lacks at quiet". Not traced. Earlier faces of this class were a Fetch answered nothing while its member was outdated (fixed) and a position taken while a stub outlives the raise to read (issues/diverged-while-held.md, A position taken under the old class of S).

## A paired node holding no role on its account
`reference::a_paired_node_whose_write_failed_holds_its_role`: node 1 pairs node 3, whose device fails its 13th write (`Disk(3, 13, Fail)`). Fails the quiet check (harness/mod.rs `pairs_entered`): "node 3, paired by node 1, holds no role on its account at quiet". Not traced; a pairing step whose write failed is apparently never taken again.

## A node reads a thing unlike the reference
`reference::a_reader_reads_a_write_after_a_node_removal_as_the_reference`: node 0 makes thing 0, node 1 (another account) holds it by a strong, node 0 gives the public read; after a run node 0 removes node 2 from its account and writes thing 0. Fails `history::check`: "node 1 reads thing 0 unlike the reference" (it lacks the write its account's twin reads). Not traced.

## Lost messages
A grep over every message sent once (pushes and requests in osis-sync) for state counted done on send found none; a test or Hit of a sharing point lost with its connection was such state until `Opens::release` re-marked it (spec/sync-opens.md §5 Re-marking). The opens' pushes (Units, HeadMoved) are statements acknowledged by their answers and stated again at the next take past what was acknowledged (spec/sync-opens.md §3 Statements); stream positions move on the peer's Applied; stranded reports and deposits count on their answers; a refusal mark lifted on serving is lifted by the event being served again (spec/sync-streams.md §4 Refused).

## Writes gone alike under a cover that turned invalid
Its cause and shape: issues/covered-drop-final.md.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed, at a full-size seed of the differential at 78d1462a33 (store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`); not reached since. An engine invariant break until shown otherwise; `tools/bin-at 78d1462a33` builds the binary that reached it.
