# Minting with many things held: a large constant
> Summary: Minting one more thing is flat in what the node holds (every counted kind, per make and summed over makes), but costs about 75 ms in a debug build, much of it the account's `holds.0` compaction (a snapshot every about 4.5 + n/90 makes, each O(n)), so tests minting a thousand things or more run by hand or stay disabled.
> Priority: low
> Tags: engine, sync, performance, tests

What is measured, and how (osis `minting::*`, by-hand probes):
- **Per make** (`minting::minting_a_thing_with_admin_home_costs_what_it_changed`, the least of three makes): every counted kind flat from 200 to 2,000 things. The certificates follow derives the new unit's certificates alone (`certificates: records closed` 6, `certified: commits compared` 2 at 80 and at 400; the account's unit is not rebuilt).
- **Summed over n makes** from nothing, per make, at 500 and 2,000: every counted kind within 1.6x, but `effects: candidates` (memo removal-stamp prunes of the store catalog, amortized over as many removals as live keys) and `names` reruns, a few per snapshot.
- **CPU** (`tools/cpuprof`, 100 makes at 200 and at 2,000 held): about 4x per make, nearly all under compaction: the snapshot of the account's `holds.0`, its weighing, the cover judgment of the old snapshot against the new, covered drops, tree refs and freed links. The trigger (spec/sync-compaction.md §1) writes a snapshot once the bodies it drops cost twice a snapshot; each body counts about 3.1 KB (mostly the per-part and per-entry charge) and the snapshot about 7 KB plus 17 B per thing, so a snapshot comes every about 4.5 + n/90 makes and costs O(n): per make O(n / (4.5 + n/90)), flat only past a few hundred things.

Levers, none designed: a snapshot rewrite in proportion to the pages it changes (its weight then the changed pages too), or a weaker body charge.

## Tests run by hand or disabled
- osis `commits::changes_on_as_many_things` mints 2,000 things (by hand). Its per-thing counts jump by size; guessed: which minting commit passes home's compaction trigger depends on the size. The commit itself is linear at any size: `commits::one_commit_on_n_things_costs_linear_work`.
- osis-kit `layout::a_scroll_costs_the_same_at_any_length` mints 1,100 things in its setup, past the gate's hang limit under load: disabled (`#[ignore]`). Replay: `cargo test -p osis-kit --test it -- --ignored --exact layout::a_scroll_costs_the_same_at_any_length`.
