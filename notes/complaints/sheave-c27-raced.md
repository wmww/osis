# sheave-c27-raced
> Summary: an engine change the osis-sync oracle models landed with osis-sync red.

- 01cfc274be (a grant signal let go once its grant ended) touched only engine and perm, so its landing ran their tests; the osis-sync differential oracle (`harness/history.rs`, `Model::of` signals) models signal following and went red on every run. A rule's change should land on the tests of every crate whose oracle models it: a pointer from the engine rule (`flows::inbox::judge_signals`) to the oracle would have said so.
