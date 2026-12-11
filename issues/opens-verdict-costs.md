# Opens as a verdict: three cost tests grow per unit
> Summary: Since opens became a verdict over `proven` (notes/opens-verdict-design.md), three scale tests fail and are ignored here: a first sync's deliveries grow by about 5 per member (267 at 2 members, 283 at 5; before 285 and 277), a make's Beacons frames at 30 makes pass 10 times those at 3 (22 against 20), and an idle reconnect's opens rows grow (27 at n, 41 at 10n). Causes untraced.
> Priority: normal
> Tags: sync, tests

Ignored: osis-sync `first::a_first_sync_of_n_units_takes_the_same_round_trips`, `growth::a_thing_another_node_makes_pulls_nothing_anew`, `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n`.

Leads (guessed, from frame counts by kind at 2 and 5 members): the per-member growth is spread over Units, Stream, Applied and Fetch frames, not Head or Offer, so joins of a first sync no longer go out together: listing waits for the peer's statement of its open (spec/sync-opens.md §4 Listing), so the opens of one Offer may be listed, and their members joined, over several steps. The Beacons growth is the additions a whole generation is followed by (spec/sync-opens.md §5 Filter: a whole generation shows no change), one generation more per whole one. The idle rows: a judgement per sharing point at a take reading the engine (`Holds::outdated`, `holds_claimant`) is the first suspect; count rows per caller to find it.
