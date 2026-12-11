# A strong to a thing granted but never told of stays wanted
> Summary: A node granted read on U, never handed a locator and holding no thing with a role on U, never syncs U through a strong to it from a thing it reads: no peer answers its Wants, so strong-ref's "syncs its target" fails where it is possible.
> Priority: normal
> Tags: sync, tess-call

Shape: node 0 mints t and u, grants node 1 read on both, hands node 1 t alone, and writes a strong to u at t. Node 1 reads t, wants u (spec/sync-set.md §2) and names it in Wants; node 0 holds u yet answers only within an open on that connection covering u (spec/sync-opens.md §4 Wanted), and node 1 opens nothing of u, never having been told of its role there. u stays wanted for good. Seen while writing `promises::a_strong_holds_its_target_and_a_weak_nothing`, which reaches u through a thing holding read on it instead; repro: `promises::repro_a_strong_to_a_granted_thing_syncs_it`.

Direction: either a node wanting a thing opens it on its own proof (it holds a role there, whether or not it knows; spec/sync-opens.md §2), so the Wants is answered, or strong-ref says the weaker thing (a strong syncs its target only where an open covers it) and the promise line drops the exception.

## Recommended decision (coordinator to confirm)
Not Tess's: the first option keeps strong-ref as promised, so it is a fix, not a limit. A node wanting a thing opens it on its own proof (spec/sync-opens.md §2) and the peer answers where its roster holds the node; the peer learns only that the node wants a thing it already named in Wants. Remove `tess-call`.
