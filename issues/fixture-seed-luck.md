# Default sync tests whose verdict moves with the draws
> Summary: osis-sync default tests that pass or fail by the draws (`OSIS_SYNC_SALT`, or store draws planted: notes/testing.md, Store draws), not by the property: the wanted-blob handover, reached by no default test.
> Priority: normal
> Tags: tests, sync

The default osis-sync suite at `OSIS_SYNC_SALT=0..5` fails, besides the known `first::what_a_reader_fetches_and_drops_does_not_grow_spec_permissions_4` (every salt), also fails issues/fork-removal-unserved.md.

- **Wanted-blob handover untested**: `Engine::take_wanted` and `store::Follow::settle` hand a blob sync's store holds unopened to a commit that comes to want it (a header list's chunk fetched before the node above it). Without it the commit pends `WaitBlobs` for good. No test reaches it by construction; the chunk-first order came only at some seeds of the `three` fixture, not at 0; the harness's quiet check (`wanted_blobs_in_reach`) then catches the handover undone. Wanted: a constructed seed-0 test reaching the order (a `Follow` over a fake ground, or a scripted peer serving the chunk first), asserting the commit applies, checked to fail with the `take_wanted` loop removed.
