# rotation_holds: a sync holder takes a read secret from an invalid re-seal
> Summary: osis-engine `rotation_holds_large` seed 576175182689 fails because peer 4, a sync holder, takes a read secret for reading from a box in a commit that is invalid where it sits. The spec says such a box gives nothing (spec/keys.md §9 Reading-only secrets, last bullet). The code gives it on purpose, whatever the node's roles. Which is right is a design question. Cause checked.
> Priority: normal
> Tags: engine, spec, security, tests, tess-call

Replay: `OSIS_ROTATION_START=576175182689 OSIS_ROTATION_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_property::rotation_holds_large`, with `OSIS_ROTATION_DUMP=1` for the trace. The panic (tests_property.rs:899) reads `peer 4 (now Some(Sync)) opens .. Read epoch n4 .., made by a rotator that saw it depart (first held at step Some(31))`.

## The trace (checked with probes)
- Admins peer 1 and peer 4 lower each other (949cad, 96694c). That is a fight. The walk's side applies 96694c, so peer 1 ends as a reader.
- Peer 0 holds 949cad and reads on peer 1's side. It removes peer 4 (ede569) and makes read n4 [171]. That epoch's keyset carries 949cad, so it belongs to peer 1's side.
- Peer 1 does not yet hold ede569. It re-grants peer 4 read (31265b), which on its side is ordered after ede569. Peer 0 grants peer 4 sync (defcd7).
- X is peer 1, still on its own side. There peer 4 is a current reader, so peer 1 re-seals peer 4 at [171] in `boxes`. On that side this is correct.
- Peer 4 receives the re-seal on the walk's side. There peer 4 holds only sync, and 949cad and 31265b are defeated. Peer 1 is only a reader, so its `boxes` write is invalid. `apply::keys::read_invalid` still opens it, and peer 4 holds [171] reading-only (`reading` = 1, `may_take_role` false). It drops [171] later, at the lost-access check.
- On the walk's side [171] is never established, at any peer, so every write naming it is excluded. Peer 4 therefore reads nothing that side wrote. What [171] opens is peer 1's side's content, and on that side peer 4 is a re-granted reader.

So no side's content leaks. What breaks is the rule about which secrets a node takes.

## The gap
- Spec: a box gives nothing, not even for reading, while the node's roles do not give its role (spec/keys.md §9 Reading-only secrets, last bullet, and §15 No secret taken back). The only bootstrap is a claim's box, and only while the node holds no grant on the thing, alive or ended (§15 From a claim).
- Code: `Core::ingest_view` applies `may_take_role` only to applied state. Pending and invalid boxes are read for reading whatever the node's roles. The comment there says "a pending one's are a grant's still to be judged". notes/expiry-creation-design.md (Reading-only secrets) relies on this: a grantee opens a unit whose only key is in the pending grant.
- Tests rely on the code's rule. When `ingest_view` was made to follow the spec (pending reads filtered by `may_take_role`, claimed epochs still given), 21 engine tests failed. Among them: the reading-only budget tests in `apply::keys::tests`, `rotation::tests_property::a_grant_by_a_lowered_admin_leaves_its_grantee_reading`, `the_lowered_granters_removal_shuts_its_grantee_out`, `flows::a_pending_grant_read_before_and_after_its_author_is_known_is_one_source`, `parts::waiting_parts_boxes_are_read_in_either_order`, `validity::a_path_waiting_opens_when_a_pending_commit_gives_its_roles_secret`. The property's `left_reading` excuse also assumes the code's rule.
- Commit e050950580 wrote the spec bullet "as the code does". It never was.

## Options
1. **Spec as written**: a pending or invalid box gives a role's secret only where the node's roles give that role. The grantee bootstrap then runs through claims alone. The tests above get rewritten, and the property passes for the right reason.
2. **Role-blind reading** (the code): fix the spec bullet. The property's premise is then wrong here: an epoch whose names the settled side defeats carries no content of that side, so it should not count as a leak. Cost: a lowered or removed node keeps reading-only secrets from invalid boxes for as long as it holds the invalid commit (lost access drops them only when it holds another secret of the thing).
3. **The claim's condition for every pending or invalid box**: it gives for reading where the node's roles give the role, or where it holds no grant on the thing of its own things or things it reads, alive or ended (as §15 From a claim). This keeps the stranger and grantee bootstrap and the lowered admin's grantee. A node that holds or held a grant is judged by its roles, so peer 4 takes nothing. This changes the spec bullet and both copies of the condition. It has not been tried against the tests.

Option 3 seems the most coherent to the tracer: a node that never held a grant gains nothing beyond boxes sealed to it, and a node that was told it lost the role takes nothing back. It is a keys-design call, so it waits on Tess.

## Proposed rule
notes/store-sides-design.md (2 What a box gives): option 2, stated as one rule for readers and stores. A box gives its secret for opening whenever it opens while its commit is not taken in, whatever the node's roles; a secret is held for a role only from a box in a commit taken in. Option 3's "never held a grant" clause is a carve-out, and options 1 and 3 both need a role check on every side at a store. The property then counts a leak as a value read or an epoch encrypted under, never a secret held for opening. The choice left for Tess is stated there (Questions, 1).
