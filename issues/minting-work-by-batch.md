# Minting n things: per-thing work moves with the batch size
> Summary: Minting 2000 things, each a unit, takes about 2 minutes in a debug build, so osis `commits::changes_on_as_many_things` runs by hand (its 200 vs 2000 linearity check passes); some per-thing work ran for 3/4 of the things up to 160, 1/2 at 200 and 240, all from 320 on, as the four minting commits and the delivery take another path (counted before thing units; count again).
> Priority: normal
> Tags: tests, engine, sync

Checked (counts by size, `create` step): `path wait: write read` 30, 60, 90, 120 at 40..160 things; 100, 120 at 200, 240; 321, 401 at 320, 400. `status: stranded`, `dial peers`, `life: role duty owed`, certificate follows show the same shape. Guessed cause: home's `holds.0` compaction (a snapshot at b derives each listed thing at once) triggers in a different minting commit by size. What the check needs: sizes whose minting takes one path, or a check per thing of each kind. The commit itself (write and apply) is linear at any size: `commits::one_commit_on_n_things_costs_linear_work`.

The time: about 150 s for 200 then 2000 things, nearly all minting; each thing is a unit with its own dial peers, stranded judgement, role duty, credentials and certificate follow. Before units per thing the test ran in seconds.
