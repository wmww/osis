# A removal can void the key it makes
> Summary: A remover once lowered by the party it removes leaves that lowering out of its list, so the lowering falls. The remover's own basis reaches it, so nothing the removal writes of keys counts: the thing has no current key, the new key's secret is dropped as spent, and the remover is told it is stranded. No fork is needed.
> Priority: critical
> Tags: perm, keys, spec, engine

## Smallest example
Alice shares T with Bob at write, lowers him, and then shares it at admin. Bob removes Alice.

`OSIS_WORLD_START=226697737877 OSIS_WORLD_SCRIPT='[Mint(1), Share(1, 0, 0, Write), Lower(1, 0, 0), Share(1, 0, 0, Admin), Quiet, Remove(0, 0, 1), Quiet]' cargo test -p osis --test it -- --ignored --exact promises::replay_a_world_script_by_hand`

It fails with "notified Stranded(Stranded { thing: .., by: {} }) unexpected": Bob opens 0 of 0 current keys and owes a rotation. Without the first share and the lowering it passes. The role walk that spec/validity.md §1 replaced kept 1 current key in both. Found by `promises::promises_hold_of_any_history_plain`, seed 226697737877, where a fork and a restart come after it and play no part.

## Cause
Traced, by what each role commit's keys count as at Bob's node. Two rules do not fit together:
- spec/validity.md §1.8: a removal's list names no act that takes from a grant its own path rests on. So Alice's lowering of Bob falls, though Bob had it and his later grant does not need it gone.
- spec/commits.md §2 Basis: a commit rests on every end its basis reaches, and spec/keys.md §1 counts its keys only where each stands. The removal's basis was chosen before it, when the lowering stood, and reaches it. So do all role commits of T since.

## Not checked
Whether Bob's next rotation mends it, what a writer can do on T until then, and what other nodes read.

## Direction
Undecided, and to be modelled first. Either the list leaves out such a lowering only where the removal's path would fail with it named (here a later grant stands over it), or a removal's basis reaches no end that the removal itself fells.
