# Sync differential: failure classes beyond the gate's seeds
> Summary: the sync differential: 5 of 100 full-size seeds fail (23 a value the model does not read, 45 a held-history weak's stub the node lacks; undiagnosed: 9 an engine Corrupt, 68 a read unlike the reference, 82 a certificate-blob settle); at small size also a thing kept unread behind its readers' head and a caught-up reader lacking a must-hold body.
> Priority: normal
> Tags: sync, engine, tests

Seeds move whenever commit bytes or delivery order change: work from the scripts, and turn each class into a hand-written test (notes/principles.md, Never pin a seed). Replay a seed: `OSIS_FULL=1 OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain`; the 100 run in two `tools/heavy` holds of 50 (`OSIS_SYNC_START=0`/`50`, `OSIS_SYNC_SEEDS=50`; about 170 s wall each at load 100). A failing check prints the history as a script; `OSIS_SYNC_SHRINK=1` shrinks it, in a hold, from a copied test binary (edits to the tree then do not rebuild under it); the seed timeout counts per candidate, so a full-size shrink needs no raised `OSIS_SEED_TIMEOUT_SECS`. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`: full size is 3 accounts over 4 nodes). Each seed below fails on main.

| Class | Seeds (full size) |
|---|---|
| A node reads a value the model does not | 23 ("node 3 reads thing 3: Some(Str(\"v5\")), the model does not") |
| A stub the model holds that the node does not | 45 ("node 2's sync set holds thing 2 as None, the model Some(Stub)") |
| An engine error at the end of a history | 9 ("end of history: Some(Corrupt(\"a verified delta failed to decode again\"))") |
| A node reads a thing unlike the reference | 68 ("node 2 reads thing 0 unlike the reference") |
| A settle leaves certificate blobs missing | 82 ("effects read: certificate blobs: .. kept Some(CertBlobsMissing { .. wait: Some(84) }), a settle with nothing it read written gives CertBlobsMissing ..") |
| A node keeps a thing unread at a step behind its readers' head | small size `OSIS_SYNC_START=881276323559` ("node 0 keeps thing 0 unread at step .. (3 deep), its readers' head is 5 deep") |
| A caught-up reader lacks a must-hold body at quiet | small size `OSIS_SYNC_START=684376802703` |

Shrink from the seed with the property's shrinker: a replayed script does not shrink.

## A node keeps a thing unread at a step behind its readers' head
Small size `OSIS_SYNC_START=881276323559` ("node 0 keeps thing 0 unread at step .. (3 deep), its readers' head is 5 deep"). Not shrunk, not diagnosed. Full-size seed 45 reached it too (node 1's account given sync on thing 0, removed, given read, removed and given sync again; node 1 kept thing 0 unread by the last grant's claim alone, the older claims' epochs not covering the removal, and stayed at that step while the readers' head moved two steps on); it fails earlier now (below).

## A stub the model holds that the node does not (45)
"node 2's sync set holds thing 2 as None, the model Some(Stub)": thing 2 (account 1's inbox, which the public reads) is named by a grant fire held in account 0's inbox thing 1, which node 2 reads; the model counts that held-history weak (`history::Model::of`), node 2 holds no stub. It fails alike with every grant-signal rule but the fire's weak gone (spec/sync-inbox.md §5), so it is no signal-rule question: start from what node 2 holds of thing 1's fires and whether `units::stubs_by` sees that weak.

## A node reads a value the model does not (23)
"node 3 reads thing 3: Some(Str(\"v5\")), the model does not", node 3 holding an admin role on thing 3 the model does not give it. Not shrunk, not diagnosed.

## A caught-up reader lacks a must-hold body at quiet
Small size `OSIS_SYNC_START=684376802703` ("must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): [(0, 2, ..)]"), failing on main (a gate's base replay). Not shrunk, not diagnosed.
