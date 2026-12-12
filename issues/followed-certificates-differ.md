# A node's followed certificates differ from those derived anew
> Summary: World seed 120 (`promises_hold_of_any_history_plain`) failed in engine's debug check `sync/certified.rs` ("the followed certificates differ from those derived anew") before 753b0c5918 (a blind store takes again the role parts a loss forgot), and passes after it, even comparing at every follow. How a missing `secrets.0` part makes the followed certificates go stale is untraced, so an untracked input of `Engine::sync_certificates` may remain, hidden by that fix.
> Priority: normal
> Tags: sync, tests

**Replay** (main lacks it): `tools/bin-at 35ded19b41 OUT -p osis`, then `OSIS_WORLD_START=120 OSIS_WORLD_SEEDS=1 OUT --ignored --exact promises::promises_hold_of_any_history_plain`. 103 steps, failing at the last (`Device(0, 1, Unsynced)`); with the check run at every follow (patch `follow_due`'s `compare` to true) it first fails there too, and 753b0c5918 passes so patched.

**Seen**: at node ekJs.. (a node thing; its node was lowered to sync on thing 0, then removed from it at step 98), unit KbuV..'s thing unit: the followed certificates carry parts {0, 1} of the minting commits of ekJs.. and r1b.. (`commits` and `walk`, as holders' public key records), the certificates derived anew carry those commits as mintings alone. So the follow kept KbuV..'s holders from before some change of its roster, or of what that roster reads, that it did not record.

**Direction**: find which read of `sync_certificates` (`roster_of`, `public_key_record_into`, `role_records_into`) moved without its `memo::Effects` key moving, on the base above; if it is the blind store's epochs (established once the rotation's `secrets.0` part is held), it is a real untracked read, still there after 753b0c5918.
