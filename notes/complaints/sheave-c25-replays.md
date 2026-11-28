# sheave-c25-replays
> Summary: pertest.py run with a MATCH for one binary built every crate's default tests first.

- `tools/pertest.py run OUT "osis-sync it differential::"` runs `cargo test --no-run` over the whole workspace before filtering, so measuring 39 tests of one binary waited about 15 minutes on engine and other crates' test builds the task never touched. Prevent: build only the packages the MATCH names (`-p <package>`), or take `--bin PATH` for an already built binary.
- `tools/mutate.py`: when one mutation of a batch fails to build, the rebuild of the rest drops the `FILE:LINE` form and refuses an OLD that occurs several times, wasting an engine relink. Prevent: keep each site's line through the rebuild.
