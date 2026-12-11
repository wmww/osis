# Covered drops re-walk their whole cover chain every round
> Summary: A part dropped as covered keeps standing while a held valid snapshot on its chain of covers carries it (`retention::cover_carries`, read by `drops::judge` through `stands`). Each verdict walks the whole chain, and each new cover moves the chain's head, so every older verdict on the key reruns: k snapshots of a purge-on-replace key cost O(k³). Checked by instruction counts.
> Priority: normal
> Tags: engine, performance, tests

**Seen in**: engine `it` `scale::dropped_snapshot_frontier_is_linear` (35.7 G, the costliest test of its module), whose setup (`dropped_frontier`) has the writer commit 2 writes then snapshot one purge-on-replace key, k times. The setup alone: 1.7 G at k = 15, 6.5 G at 30, 37.0 G at 60. 90% of it is `engine::end_drops` → `drops::settle` → `drops::judge` → `cover_carries` / `covers_named` at the writer.

**Cause (checked by profile, not by a fix)**: part x's chain is x → S1 → S2 → ... → Sk (`Dropped::covered_by`, each snapshot dropped at the next one's cover; spec/validity.md §2.6, one carries as the covers it dropped under do). `cover_carries` walks to the chain's end, reading each link's meta, and does not stop at the first carrier. A new snapshot drops the last one, moving a meta every older verdict read, so all O(k) verdicts are due and each walks O(k).

**Direction**: a cover's "carried along my chain" as a value with early cutoff per link (`osis_base::memo::Cutoff`), each verdict reading only its direct covers' values: a new cover then moves one link, whose value stays true, and nothing above it. Done when the setup counts at k = 15, 30, 60 grow about linearly; then the scale test can also assert the setup's own work (a commit and a snapshot flat in k).
