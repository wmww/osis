# A copied world's memo runs differ from the original's
> Summary: engine `copies::a_copied_world_goes_on_as_the_original` fails (ignored): after the same further steps, one `due` of the `sync: bodies` cutoff (`Core::sync_bodies`) finds 13 candidates in the copy against 1 in the original, so `effects: candidates` reads 62 against 50.
> Priority: normal
> Tags: tests, engine

Failing assertion: `assert_eq!(ran, runs(), "memo and phase runs")`, left `("effects: candidates", 50)`, right `("effects: candidates", 62)`; everything else (commits, reads, indexes, stored bytes) agrees. It began with keys through holding, whose harness telling (`LocalPeer::tell_peer`) follows locators in every `sync_all` (`Engine::follow_locator`: `retake` in a transaction of its own). Not found: which of the cutoff's inputs the copy (`Engine::test_copy`, `Cutoff::clone` resetting `stale`) carries differently. A by-hand probe printing each `Effects` name and candidate count at `due` (memo/effects.rs, under `full`) narrows it to the one call.
