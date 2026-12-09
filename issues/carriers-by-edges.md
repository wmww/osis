# Carriers forget by edges, not by state
> Summary: spec/commits.md §4 Pending storage says a pending commit is kept only while something carries it, but forgets on two edges (its last carrier going, or a take from none). The state reading would forget an own commit a side switch excluded (nothing carries it) and a memory commit waiting for pages, so `apply::carriers` stays a hand list (`Core::carriers_due`) and is no verdict table yet.
> Priority: low
> Tags: engine, spec

Cause checked: the carriers table built as "pending with no carrier: forget" failed `rotation::tests_forks::a_write_waits_on_the_side_excluding_its_epoch_and_returns_on_switching_back` (tests_forks.rs:679 `his write waits there`: the excluded own write was forgotten) and `apply::tests_paged::memory_commit_waits_only_signed` (tests_paged.rs:1151 `applied once its pages arrive`).

Direction: make the property and the rule one. Either what keeps such copies is a carrier of its own (a held commit's waiting parts, an own commit, the memory lane), so "pending with no carrier" is the whole rule and a verdict (notes/verdicts-design.md, The tables 5), or the spec's first sentence is restated to the edges it means.
