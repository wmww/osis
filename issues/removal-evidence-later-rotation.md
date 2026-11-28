# A removal's evidence logged after a later rotation never opens at the removed holder
> Summary: certificate blobs go under the roles secret of the epoch the newest one supersedes (spec/crypto.md §5 Who wraps under what), so a holder removed at the last rotation opens its removal's evidence only while no later rotation happened before that evidence was logged; any rotation soon after a removal (another holder removed) is enough, and the removed holder keeps its removal pending for good, its role and what it read with it.
> Priority: normal
> Tags: security, sync, engine

Reproducer: `holding::a_reader_away_judges_its_removal_past_a_later_rotation_spec_crypto_5` (ignored until fixed). Bob's node 1 makes T0, grants Alice and a thing K read; Alice away; Bob's node 2 removes Alice, then node 1 removes K; back, Alice pends the removal on `MissingChain` of node 2 (Bob's account's grant to node 2, a certificate copy) and keeps reading T0. Without node 1's rotation it passes. Likely cause (guessed, not probed): another's certificate is logged at the end of a pass (spec/sync-judgement.md §3 Own store), not with the removal, so by the time node 2's chain copy goes under T0's sync ID node 1's rotation has moved the newest epoch past the one Alice holds. Either way this is the ordinary case, not a corner.

The rule needs the evidence to open under an epoch the removed holder holds, whatever rotated since. Shapes: wrap each certificate blob as the commits it is evidence for are wrapped (the oldest such epoch; its cost, a walk of each rotation's evidence per blob sealed, notes/sync-access.md); or the evidence travels with the removal's own commit, already wrapped under the superseded epoch.

No test reaches the sync-only cut's wrap (`Engine::seal_sync_cut`) or a certificate copy's `Engine::rewrap` under `cert_wrap_secret`: putting `wrap_secret` back at either fails nothing. A fix here should cover both.
