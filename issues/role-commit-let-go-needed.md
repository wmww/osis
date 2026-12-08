# A name arriving after the named was let go: untested
> Summary: A role commit let go as giving nothing keeps its header while an entry of it is known and counts missing again when a held body comes to name it (`Core::name`, `retention::let_go_moved`), so a keyset of M carrying a lowering N let go should fetch it. No test covers that route; the grant-write face has one.
> Priority: low
> Tags: tests, keys, engine

The rule: spec/validity.md §4 What a node keeps. A let-go commit is missing again when a role on a thing it is on moves (tested: `disputes::a_grant_let_go_is_wanted_again_once_its_lowering_is_void`), a side is chosen there (tested: `disputes::of_the_other_side_only_the_contested_write_is_kept_and_switching_fetches_the_rest`), or a held valid `keys.0` body names it (untested).

Wanted: a lowering void at N let go; later a keyset of M carrying it reaches N through M's units while a source still shows the lowering's entry; the lowering must count missing, and once brought the keyset counts as arrived (`Core::keyset_names_held`). Where no source shows the entry any more, N forgot the header and nothing is owed (gone alike).
