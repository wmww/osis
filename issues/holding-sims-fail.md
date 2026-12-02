# Sims fail since keys through holding
> Summary: Since cards, inboxes and grant signals went (7ed993231b), osis-sync's model-checked sims fail on every seed (a node reads a thing the model says it does not: the differential model has no locators) and osis-sim's `crash_restart` and `remove_while_writing` lose writes at quiescence; each needs its cause found and fixed.
> Priority: critical
> Tags: tests, sync, engine

- osis-sync `sims::{a_peer_refusing_role_entries, store_failures, lost_and_repeated_messages, crashes_and_restarts_in_place}_plain`: `node 1 reads thing 0: ..., the model does not`. The history's `Grant` step tells the grantee by a locator; `history::Model::of` gives the held-model no `net.locators`, so the model never lets the grantee enter (issues/told-grants-in-tests.md). Either the model follows the locators the nodes follow, or the step tells the grantee another way the model has.
- osis-sim `crash_restart` (most seeds): `at quiescence node N lacks node M's write ..., which it reads by the history`, once a rebuilt-index mismatch (`Commit(...)`). The sim tells grantees by an engine-level `follow_locator`, which is in memory and gone at a restart (osis-sync persists its redemptions; the sim bypasses it). Check whether that alone explains it, or whether a node holding a granted thing by a strong after a restart fails to re-enter.
- osis-sim `remove_while_writing` (seed 440346376017): `node 2 lacks what node 0 sends it of ... (parts {1, 2})`.
