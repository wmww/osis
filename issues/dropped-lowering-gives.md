# A dropped lowering's drops stand, but it counts as giving nothing
> Summary: A lowering the walk applied and that a later lowering then dropped keeps its own drops (spec/validity.md §1.6: nothing is undropped), so holding it changes the reading; `Core::judge_gives` still counts it as giving nothing. Letting it go moves a read, and with the let-go rule (spec/validity.md §4 What a node keeps) the node lets it go and fetches it back for ever.
> Priority: normal
> Tags: engine, perm, sync

Traced at `OSIS_LETGO_START=10 OSIS_LETGO_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact disputes::letting_go_reads_as_keeping_large`: on P, c removes a holder (W, earliest `ts`); b removes c (X, later); another admin removes b (Y, later still). X applies and drops W (W is not in X's list); Y then drops X. X applies nowhere, so no op of it is applied and `judge_gives` lets it go; W stays dropped only while X is held. At the reader letting go: X let go, W applies, a role on P moved, X counts missing (`retention::let_go_moved`), X fetched, W dropped, X let go again, and so on. Through sync this needs the bringer's budget full (else the entry is kept charged and nothing is released), but the fetch never ends.

Likely the same cause as the read moved in issues/order-plain-fails-on-main.md (Letting go moves a read), not traced there.

Wanted: a role commit holding a lowering whose drops hold a held part gives (spec/validity.md §4 says the opposite: "every other grant write the walk does not apply gives nothing"), judged again whenever what a lowering's drops hold changes; or a walk in which a dropped lowering's drops go with it. Which one is a model question (notes/forks-principle.md redesigns this code). A fix removes the known lines of `disputes::letting_go_reads_as_keeping_plain` and `_large` naming this issue (about 4% of seeds).

`OSIS_LETGO_START=751990763001` (the same test) fails otherwise: "the reader letting go reads P's roster unlike the one keeping all". Not traced; listed here as the likeliest cause.
