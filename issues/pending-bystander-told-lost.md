# A node granted after a fork, holding both lowerings at once, is told lost access
> Summary: In `promises::a_node_holding_both_lowerings_at_once_holds_the_thing_pending` on a world of seed 28 (it passes at 36), node 2, granted write on t by fork party 0 after the fork, holds both lowerings at once and is notified `LostAccess` on t, though it never read t on either side. Untraced.
> Priority: normal
> Tags: sync, engine

**Replay**: `cargo test -p osis --test it -- --ignored --exact promises::repro_a_node_holding_both_lowerings_at_once_is_told_no_loss`: `manual net: node <node 2> notified LostAccess(About { thing: <t> }) unexpected (...; lost read access: secrets and what only they read dropped)` (`net.rs`, `check_notified`). The same steps at seed 36 notify nothing; the seed decides only identities and rng draws, so an order (of keys, IDs or deliveries) decides it.

**Direction**: find what node 2 judges lost: a secret it held only for opening while t was pending (spec/keys.md §15), or a box from party 1's side. A pending node lost nothing it read; if the rule tells it, the rule is wrong, else the notification is.
