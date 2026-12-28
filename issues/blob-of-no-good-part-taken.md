# A blob none of whose parts is the commit's is taken as its header
> Summary: The engine refuses a blob whose parts all miss their hash or are all bad, but takes one whose parts all have markers the commit does not take, or all lie under a bad path entry, as the commit's header alone. The spec refuses each.
> Priority: low
> Tags: engine

By reading, not run (spec/commits.md §4 Judged alone, A blob). Smallest cases:
- a durable content commit whose one part is on a `+` aspect: in `examine` (`apply/mod.rs`), `only_junk` asks that some part fit the commit's class;
- a split commit whose entries all open to bad paths: `settle_paths` takes the parts out before `only_junk` counts them.

Nothing is read wrongly: the commit is held as a header no part follows. Direction: count the parts before either drops any, and refuse where none is good or waits.
