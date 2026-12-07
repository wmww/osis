# A stamp fixed while its refused entry is in hand: untested
> Summary: At a node keeping S unread, an entry refused for its stamp and then announced again under a good stamp must be taken. The cause found (`settled` keeping the refusal as the blob's outcome) is gone: the new announcement rewrites the entry's row and its want is judged again (spec/sync-judgement.md §4 Rows and Wants). Wanted: the test, then delete this issue.
> Priority: low
> Tags: sync, tests

A face of issues/diverged-while-held.md.

Steps (core/sync/tests/it/streams.rs, `Pair::kept()`): a sends x under a bad stamp (b refuses it, code 1, keeping its row); a stamps x well (`Store::take_stamp`) and its push announces x without bytes; b must fetch and take x. Rule: spec/sync-streams.md §4 Refused (a new stamp goes as its own event and is judged as such).
