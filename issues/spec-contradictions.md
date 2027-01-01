# Spec rules that contradict each other or a stated property
> Summary: Places where two spec rules, or a rule and a property, cannot both hold as written, each with the choice to make.
> Priority: normal
> Tags: spec

1. **Convergence against forks.** spec/overview.md, Convergence: nodes that exchange what they hold come to read alike. spec/validity.md §5: two nodes on different sides of a fork do not. Direction: state the weaker property, alike given the same side.
2. **A relay-only commit's tables.** spec/commits.md §2: its deltas are laid out as a snapshot's with empty tables. spec/crdt.md §8 makes a snapshot lacking a `Frontiers` entry for a session source bad input, and wants a `Facts` entry per `Commits` entry. The code stamps the fire with the node's session and leaves the tables empty (engine `Engine::relay`, `Engine::build_relay`). A second implementation cannot tell which are empty. Direction: give such a part a layout of its own, the fire's value (gone with issues/ephemeral-signals.md).
3. **The client port is not whole in the spec.** spec/wire.md §11.2 takes the forms of read results, paths, ops and commits from notes/client-port.md until they are stable.
4. **The cap on an actor's floor.** spec/keys.md §8 caps it at the greatest `n` of a current key, and gives a rotation's key the greatest floor of the reading actors, without saying whether the key being made counts to the cap. If not, a grant stating a floor above every key's makes each new key due again without end. osis-keys counts it (`ThingKeys::within`, `plan`). One sentence in §8.
