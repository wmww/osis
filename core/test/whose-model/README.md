# whose-model
> Summary: The model behind notes/studies/whose-commit.md: whose a commit is once an actor's keys have changed, and who replaces keys. To be thrown away, or to take roles-model's place, once that design is built.

- `src/lib.rs`: what a node holds of one thing and how it reads that. What upholds and strikes what is settled by roles-model's `Case`. `Off`: the controls, each a rule left out.
- `src/play.rs`: honest nodes that act, and write what they owe.
- `Mend` in `src/lib.rs`: changes to the note's rules that stop what broke them (the note, Attacked). `tests/attack.rs`: the stories. `tests/apart.rs`: honest people long apart, some gone for good; by hand `table`, and `one` with `SEED`, `GONE`, `LEAVES`, `ALL`.
- `tests/hand.rs`: stories. `tests/search.rs`: random plays with somebody who is put out and lies. `tests/ends.rs`: who replaces an actor's keys, by itself.
- By hand: `cargo test -p whose-model --test search -- --ignored --exact large --nocapture` (`RUNS`), and one run of it with `TRACE=1 SEED=N` and `one`, with `MEND` the letters of mends.
- What is not modelled: the note, What was modelled.
