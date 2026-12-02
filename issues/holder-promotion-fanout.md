# Promoting a dependent holder re-seals everything it holds
> Summary: Branch `cleat-addresses`: a dependent holder B is sealed through its independent I's keysets; once B gets secrets of its own (any grant on B), every box to B naming I's keyset is stale, so each thing B holds a role on must be rotated by one of its own rotators before B's new holders read it. A cost O(things B holds) per promotion, and a wait (or a stall) for B's new holders: "promotion changes keys only" (notes/thing-addresses.md) does not hold.
> Priority: normal
> Tags: tess-call, keys, engine, spec

## What happens (checked)
B dependent of I holds roles on C1..Cn (boxes to B name I's keysets, spec/crypto.md §4 Dependent holder). A grant on B as target makes B independent (spec/permissions.md §3). From then:
- every box to B naming I's keyset is stale (Stale, the Dependent holder clause; DepHolder.tla `DH_nopromo` shows it is needed once I can be lowered on B), so each Ci is due a rotation, made only by a node that may rotate Ci and holds its epoch;
- B's new holders hold B's secrets, not I's, so they read no Ci until that rotation (or a re-seal at B's own keyset) reaches them. A writer of Ci reaching it only through B is stranded on Ci meanwhile: its grants on Ci fail with `NoSecret` (`role_paths::finding_a_may_grant_grants_path_does_not_grow_with_history_spec_wire_4`, core/engine/tests/it/role_paths.rs:421: `Keys(NoSecret(Sync))`).

The failing tests on the branch are all this one cause (a holder granted while dependent, promoted by a later grant on it, its targets not rotated by an admin pass in the harness): `role_paths::{every_stated_role_path_is_a_chain_of_held_grants_spec_wire_4, the_engine_judges_stated_role_paths_as_a_walk_afresh_does, finding_a_may_grant_grants_path_does_not_grow_with_history_spec_wire_4}`, `evidence::engine::every_node_of_the_role_paths_world_passes_the_evidence_check_spec_permissions_4` (`grant ...: keys: no secret held for role Sync`), `keys::link_key_opens_deep_holder_chain_spec_crypto_4` (`levels left unopened`; passes when peer 0 rotates every chain thing after the last promotion).

## Why it is the design, not the build
B's new holders hold only B's secrets; a box naming I's keyset opens only for I's holders. So after B's holders diverge from I's, every Ci must be re-boxed to B at B's own keyset: O(n) work by Ci's rotators, whatever the rule. Promoting holders before any grant (as main does) avoided it by never sealing through I.

## Options (for Tess)
- Keep it: promotion costs O(things held) re-seals, and B's new holders wait for Ci's rotators' pass ends (a stranded report reaches them). The cost table in notes/thing-addresses.md is wrong for promotion.
- Narrow the clause: a box naming I's keyset stays valid while B's holders are still I's reach (B's only keysets are its promotion keyset, which boxes I alone, spec/permissions.md §3 Own secrets add only); stale once B rotates for a departure (`DH_nopromo` still passes if staleness waits for B's first keyset made knowing a departure: to be modelled). New holders of B still need a re-seal of each Ci (one box replaced at the same epoch, no rotation): O(n) re-seals instead of O(n) rotations, lazily.
- Promote a holder before it holds anything (main's rule) and keep sealing through I only for things that never get a grant: gives up "a holder needs no secrets of its own".
