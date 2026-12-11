# A removed reader granted again cannot redeem a locator
> Summary: Admin A grants node B read on T, B redeems A's locator and reads; A removes B; A grants B read again and hands a new locator: B's redeem fails `Network("link: no holder answered")` at once, and B never reads T again, though A lists B as a reader. A share link (`make_link`) works in the same place. Untraced.
> Priority: normal
> Tags: sync, osis

Reproducer: `promises::a_reader_granted_again_reads_by_a_locator` (osis `it`, ignored on this issue). Seen first by the world driver (notes/test-design.md, The world), which judges nothing a node granted again reads of the thing, nor its writes there, until this is fixed (`Log::regranted`).

Cause unchecked. B's redeem ends before it reaches A: `redeem_over` (core/osis/src/share.rs) finds B's node no longer redeeming T at its first look, so either B's node refuses to follow a locator of a thing it once left, or A answers B's open with nothing. Start with `OSIS_NODE_TRACE` on both nodes (notes/sync-test-harness.md, Trace).
