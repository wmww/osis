# Every pending commit's boxes read again per secret learned
> Summary: A pending role commit whose boxes give a thing a new reading-only secret reads again the boxes of every pending commit that thing opens (`flows::reopen_from` → `apply::keys::reread_pending`), and each read clones, compares and drops the thing's whole epoch record: P pending commits on one thing cost O(P² × epochs). A flood of forged pending role commits pays it; engine `apply::keys::tests::author_budget_follows_held_chain` (408 such commits) is 46 G, 86% of it here.
> Priority: normal
> Tags: engine, performance, security

A face of issues/work-grows-past-change.md (coarse reruns).

## Cause (checked, cpuprof of that test)
- `Indexes::pend_opened` keys a pending commit by its openers (its things and its boxes' holders), not by the epochs its boxes and history entries need. When thing `t` learns a secret, `reread_pending(t)` reads every pending commit naming `t`, though only one with a box or history entry at the epoch just learned can open more.
- Each read is `Core::ingest_view` over `t`'s whole `ThingEpochs` (a clone, `set_chainless` over every source, a whole-record compare): O(epochs), and the epochs grow with the flood up to the reading-only caps.

## Fix direction
Reread only the pending commits a learned secret can open: index them by (opener, role, epoch) needed and hand `reopen_from` what was learned, or skip a commit whose needed secrets are as at its last read. Either must keep the open's sweep (`flows::reopen_all`, commit-id order) and every arrival order reading alike: the debug index check and the reading-only budget tests (`apply::keys::tests`) are the first checks.
