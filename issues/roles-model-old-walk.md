# roles-model still holds the walk nothing is built by
> Summary: The reference model of the old role walk, its controls, its story's sides and the studied rule `Rules::signed` compare with no code any more. osis-perm is compared with `Judging::Spec` (`paths/loops.rs`) alone.
> Priority: normal
> Tags: perm, tests

To go: `Judging::Walk` with what `judge` does under it in `paths.rs` (passes, drops, verdicts, seeds, fork candidates, `writers_keep`), the rules and modes that are its controls, `Sim::sides` and the properties of `paths/story.rs` that read by it, `paths/signed.rs`, and their tests. README.md and the findings of notes/reference-models.md that speak of verdicts, seeds and drops go with them.

Stays: `World` and its generators, `paths/loops.rs` with its tests, content, purges and closes read over it (`paths/purge.rs`, `paths/close.rs`): core/perm's tests use them. Decide per property of the story whether it is worth asking of the new rule: safety, liveness and the remover's own path were asked of it once, in the study.
