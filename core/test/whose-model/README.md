# whose-model
> Summary: The model behind notes/studies/whose-commit.md: whose a commit is once an actor's keys have changed, and who replaces keys. To be thrown away with that proposal, or to take roles-model's place if it is built.

- `src/lib.rs`: what a node holds of one thing, its side, and how it reads that. What upholds and strikes what is settled by roles-model's `Case`. `Off`: the controls, each a rule left out. `View::strays` counts the steps after which a node read otherwise than one with no side that holds the same, and no fork was shown.
- `src/play.rs`: honest nodes that act, and write what they owe.
- `tests/hand.rs`: stories, those of the attack on an earlier form among them. `tests/attacked.rs`: what goes wrong by the rules as they stand. `tests/search.rs`: random plays with somebody who is put out and lies. `tests/apart.rs`: honest people long apart, some gone for good. `tests/ends.rs`: who replaces an actor's keys, by itself.
- By hand: `cargo test -p whose-model --test search -- --ignored --exact large --nocapture` (`RUNS`, `ONLY`), and one run of it with `one` (`SEED`, `AMID`, `TRACE`).
- What is not modelled: the note, What was modelled.
