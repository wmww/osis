# A let-go role commit not wanted again
> Summary: A role commit let go as giving nothing should count missing again whenever what decides whether it gives moves (spec/validity.md §4 What a node keeps). `disputes::letting_go_reads_as_keeping_large` finds one that gives at the reader keeping all and was never wanted again at the reader letting go (route untraced); the name route has no test.
> Priority: normal
> Tags: tests, keys, engine

The rule: spec/validity.md §4 What a node keeps. A let-go commit is missing again when a role on a thing it is on moves, on that thing or on one above it (tested: `disputes::a_grant_let_go_is_wanted_again_once_its_lowering_is_void`, `disputes::a_grant_let_go_below_its_lowering_is_wanted_again_once_that_is_void`), a side is chosen there (tested: `disputes::of_the_other_side_only_the_contested_write_is_kept_and_switching_fetches_the_rest`), or a held valid `keys.0` body names it (untested).

## Given at the keeper, never wanted
`OSIS_LETGO_START=626779744958 OSIS_LETGO_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact disputes::letting_go_reads_as_keeping_large` (also 626779744992): a removal by c on one of the two things, let go at reader 3, gives at reader 4 (no dispute, not named: an applied write or one read by a giver), while both read the same rosters; nothing made it missing again at 3. Not traced: which input moved without a role moving on its thing (`Core::timelines_changed`), or whether it gives at 4 without changing a read (then the keep rule, not the let-go rule, is off).

## The name route
A lowering void at N let go; later a keyset of M carrying it reaches N through M's units while a source still shows the lowering's entry; the lowering must count missing, and once brought the keyset counts as arrived (`Core::keyset_names_held`). Where no source shows the entry any more, N forgot the header and nothing is owed (gone alike).
