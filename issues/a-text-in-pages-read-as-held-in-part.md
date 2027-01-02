# A text in pages, all of it loaded, is refused as held in part
> Summary: A node that loaded every page of an aspect is told that a sequence inside it is not loaded: the read fails, and would at each try. Nothing is lost on disk; the value cannot be read there.
> Priority: normal
> Tags: crdt, engine

Found by `any_history_is_the_same_in_pages_large`, 1 of 400 stories: `OSIS_PAGED_START=5550293 OSIS_PAGED_SEEDS=1 cargo test -p osis-engine --test it -- --ignored any_history_is_the_same_in_pages_large` stops at "a state held in part is asked for what is not loaded, and nobody loads it (`asking`)", reading `t:notes.0` whole (`get_within`).

**Checked**: the outer map and both sequences paged inside its entries were each found whole (`Loaded::close`, `Fragment::hold_whole`) right before the read. **Not traced**: what leaves one of them in part. A guess: a page is joined in at its collection's path, and records of one dot are settled at each join (`state::settle_dot`), so what a path names may move to another record meanwhile.

**Direction**: whether all is loaded is said in two places, by the pages (`PageSet`) and by the fragment (`recs::Part`), tied by a path. One of them should be the only one (issues/pieces-of-a-state-unmarked.md).
