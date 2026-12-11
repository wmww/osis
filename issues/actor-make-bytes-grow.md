# An actor's first sync grows with the actors made before
> Summary: An actor another node of the account mints reaches its second node with no unit pulled anew and no more frames per make, but the PullReply bytes per make (the actor's own unit's first sync) grow: node 0 sends 25,960 per make over 3 makes and 26,049 over 30. Untraced; may be per-make growth (about 7 bytes for each actor made before) or chance in sizes.
> Priority: low
> Tags: sync, performance

Reproducer: osis-sync `growth::an_actor_another_node_makes_pulls_nothing_anew`, ignored on this issue; fails at growth.rs `PullReply bytes per make at n and 10n` (left `{0: 25960, 1: 12830}`, right `{0: 26049, 1: 12830}`). Replay: `cargo test -p osis-sync --test it -- --ignored --exact growth::an_actor_another_node_makes_pulls_nothing_anew`.

Next: count the bytes per make one by one (make k's PullReply against k) to tell growth from noise; if it grows, find which entry of the actor's unit carries what grows (the account's chain, A's `holds.0`, certificate copies). Unlike a plain thing's make (`growth::a_thing_another_node_makes_pulls_nothing_anew`), whose bytes are not compared.
