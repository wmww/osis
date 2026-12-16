# Spec rules that contradict each other or a stated property
> Summary: Places where two spec rules, or a rule and a property, cannot both hold as written, found reading the spec whole; each with the texts and the choice to make.
> Priority: normal
> Tags: spec

Found by reading, none replayed, unless marked checked.

1. **Convergence against forks.** spec/overview.md, Convergence: nodes that exchange what they hold come to read alike. spec/validity.md §5: two nodes on different sides of a fork read differently for as long as each keeps its side, with everything exchanged. Determinism, the line above, has the exception (the trust set); Convergence does not. Direction: state the weaker property, alike given the same side. vision/abstract-model.md, Commit, says the same (issues/vision-inconsistencies.md).
2. **A relay-only commit's tables.** spec/commits.md §2: its deltas are laid out as a snapshot's with empty tables. spec/crdt.md §8 makes a snapshot lacking a `Frontiers` entry for a session source bad input and wants a `Facts` entry per `Commits` entry. The code stamps the fire with the node's session in a commit-form commit and leaves `Frontiers`, `Absorbed` and `Facts` empty (checked: engine `Engine::relay`, `Engine::build_relay`). A second implementation cannot tell which tables are empty or what stamp the fire has. Direction: a relay-only part has no merge state, so give it a layout of its own: the fire's value.
3. **Invalid or bad input.** spec/history.md §9 calls a commit whose `expires` is not after its `ts` invalid, spec/permissions.md §1.2 one naming its key wrongly invalid whole; neither is in spec/commits.md §4 Header faults, whose list reads as complete. An invalid delta is kept known and may turn valid; bad input is refused. Both faults are fixed by the header alone, so they are header faults. The code refuses the first as one (checked: osis-commit `validate`).
4. **The client port is not in the spec.** spec/wire.md §11.2 takes the forms of read results, paths, ops and commits from notes/client-port.md.
5. **Ephemeral commits in a lowering's list.** spec/validity.md §1.7 Received and §2.7 list them as durable ones. spec/sync-compaction.md §2, Dropping covered bodies, says no lowering lists one, and rests an author's keeping of its own ephemeral bodies on that. Not checked in the code.
