# Nodes stay diverged while another node holds the data
> Summary: Broken at the root: Convergence (spec/overview.md). One cause: a judgement or position taken on the inputs of one moment (a verdict, a cover, the secrets or class held, a stamp, a listing's end) is kept after those inputs move, with nothing that judges it again, so a node lacks for good data another node still holds. Faces: a refused entry restamped, a position outliving a class change, a naming kept across a raise to read, a purging setting dropped before a body written under it arrives, the covered-drop and differential classes, a dozen unbuilt sync rules. A drop where no copy is left, gone at every node alike, is fine.
> Priority: normal
> Tags: sync, engine, spec

The promise: nodes that exchange what they hold come to read alike, at the latest once a writer of that data has synced with them. Its allowed loss: a delta dropped and later valid again "is fetched from any holder; with none it stays gone, at every node alike" (spec/history.md §10 Invalid deltas). So the worry is never that data is gone, only that it is gone at some nodes while others still hold it.

## Root cause and design
A node fetches what it counts missing now. Each keep, drop, refusal or position is decided on the inputs of the moment it is made (a verdict, a cover, the secrets held, the node's class of S, a stamp, a listing read to its end); several changes to those inputs raise no want for what they turn wanted again, a stream passes for good any entry declined on arrival, a mark kept in memory is lost at a restart, and some cases give the node no route to the secret or entry it needs. Proposal: notes/convergence-design.md (every refusal a verdict judged again as its inputs move, against rows of every entry a source shows; an incarnation rule; a routes rule), with each face classified there and model core/test/tla/converge. Every face below is that cause unless it says otherwise; each wants a focused test that fails before its fix.

## Faces: missing while a copy exists (the problem)
- **A late purge of a replacer; a cover written before its commit**: issues/covered-drop-final.md.
- **Differential classes**: a storm past the delivery cap; a node reading unlike the reference; a paired node with no role on its account (issues/differential-classes.md).
- **Unbuilt rules**: stale copies not reopened on new secrets of a thing, freed links, pieces left under an old unit, two stamps on one entry, wraps, ephemeral refused for the cap, fill order (issues/sync-unbuilt.md, Convergence).
- The faces below, each with its detail.

### A stamp fixed while its refused entry is in hand
At a node keeping S in a blind store, an entry refused for its stamp and then announced again under a good stamp must be taken. The cause found (`settled` keeping the refusal as the blob's outcome) is gone: the new announcement rewrites the entry's row and its want is judged again (spec/sync-judgement.md §4 Rows and Wants). Untested: core/sync/tests/it/streams.rs, `Pair::kept()`: a sends x under a bad stamp (b refuses it, code 1, keeping its row); a stamps x well (`Store::take_stamp`) and its push announces x without bytes; b must fetch and take x (spec/sync-streams.md §4 Refused: a new stamp goes as its own event). `a_moved_head_shows_a_refused_entry_again` covers the head moving, not the entry restamped. Wanted: that test, then drop this face.

### A position taken under the old class of S outlives the class change
Seen at 1bd0a91cfc, a full-size seed (66) of the retired random differential (the "caught-up reader lacks a must-hold body" class): node 2 ends holding S read and first synced, with no source showing an entry node 0 holds. Trace: S is a member at node 0 as a stub (served role entries alone); node 2's holding is raised to read, S leaves the connection and comes back as a reader member, and its join names a cursor (where it stood as a stub) instead of joining from the start; the stub listing node 0 served before the raise moved S's place to its end after the raise's pull from the start. Breaks spec/sync-opens.md §6 Incarnations (Of the class: a side whose own class of S changes keeps nothing of where S stood at any source). Fix: keep with each place of S the class it was taken under and join from the start when a member comes back under another class; a reply served under the old class moves nothing. S's first sync is a verdict over the place (`streams::first_ends`), so the same stale place ends it under the new class too. Wanted: a streams test (stub member, holding raised, stub listing applied, rejoin as reader).

### A naming stated in the step a unit stops being kept in a blind store stays shared
Not reproduced now: the script below passes on worlds 0, 8, 11 and 14, and `reference::a_grantee_meeting_rotations_past_its_grant_takes_its_claims_secrets` on seeds 1 to 24. Seen before as "node 0 and node 1 hold different shared sets on their connection" with `[Partition(1, 2), New(0), New(0), Grant(0, 0, 1, Reads), Grant(0, 1, 1, Syncs), Rotate(0, 0), Give(0, 1, Holder::Thing(0), Reads), Run]` (`reference::holds_on(8, 3, 3, ..)`): node 1, keeping thing 1 in a blind store, meets thing 0 after its rotation and comes to read thing 1 through thing 0's grant, stating the kept unit of thing 1 within thing 0's open and retracting it within thing 1's alone. Guessed cause, unchecked: `moved_naming` (core/sync/src/opens/mod.rs) states a moved naming only in the opens where its old and new naming differ, an edge over the naming of one moment; a statement per (connection, open, unit) judged from the naming now would rule it out by construction.

### A purging setting dropped before a body written under it arrives
Cause read from the rules, not reproduced. The last setting purging on replace for an AK is kept only while a known commit there is stamped before its end (spec/history.md §3 Settings kept), the one clause of settings kept that reads the headers held. A node knowing none drops it; a body written under it that reaches the node later (from a store, or a holder met later), replaced after the purge ended under a keep, is then shown as history there, while a node holding the purging setting never shows it: purged content shown. The drop was judged on the headers of one moment and is not judged again as a body arrives. Directions: a body written before every held setting waits for the setting (spec/history.md §3 Waiting for the setting, readers too) until a complete pass shows no older one, a dropped setting such a body needs counting as missing (a setting's drop standing on the bodies held, which the oldest-first rule otherwise avoids); or the last purging setting of an AK kept for good (with settings going oldest first, that keeps every setting written after it).

## Faces: gone everywhere alike (fine)
- **Writes gone under a cover that turned invalid**: no valid body is left at any node; only the differential's missing excuse remains, a test gap (issues/covered-drop-final.md, Writes gone alike under a cover that turned invalid).

## Not a problem
- Data gone at every node alike, whatever judgement dropped it and whether that judgement later reverses.
- Waits the promise allows: a left-out holder converges once a writer of the thing and one of its nodes sync; its lack of a bound is issues/waits-on-a-designated-node.md.
- Reads that differ by arrival order and then settle alike (determinism, not convergence).
- Parts counted missing that no holder has (asked and never answered): issues/stale-role-entries-while-wants-unanswered.md.

## What deciding needs
- Settled (notes/convergence-design.md, Drops): a fallen purge is fetched back from any holder, with none it stays gone; the replaced write comes back from any holder; a row per entry a source shows.
- Diagnosis of the undiagnosed differential classes against the proposal.
