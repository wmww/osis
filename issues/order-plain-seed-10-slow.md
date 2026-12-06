# order::held_set_decides_plain seed 10 runs past 90 s
> Summary: `OSIS_ORDER_START=10 OSIS_ORDER_SEEDS=1` of `order::held_set_decides_plain` did not finish in 90 s (other seeds 0..16: 2-7 s each), and a run over seeds 8..32 went over an hour at about one core. Seen with and without the least-fixed-point `judge_gives`; not yet bisected. Find what the seed spends its time on (a hang, or cost growing with something).
> Priority: normal
> Tags: tests, engine

Rechecked at 15cbffb471: still running after 3.5 minutes at one core.
