# osis-perm leaves a commit out of a list that the model names
> Summary: In one generated tiny world a list leaves out one commit more in osis-perm than in roles-model. Untraced which of the two has spec/validity.md §1.8 right.
> Priority: normal
> Tags: perm, tests

`paths_tiny_agree_large` (core/perm/tests/it/paths/mod.rs) fails at gate offset 997970633908, on `Paths::unlisted` and the model's `left_out`:

`tiny TinyMode { flags: true, detached: false, keys: false, honest: None } world 1005110587087: left out along [(129, 1), (1, 10)] at 9: model {1, 8}, here {1, 8, 11}`

Replay: a test calling `tiny_run(1005110587087, 1)` there. Not caused by the change whose gate found it, which touches neither rule.
