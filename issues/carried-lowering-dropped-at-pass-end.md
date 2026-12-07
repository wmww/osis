# A lowering a held keyset carries is dropped at a pass end and never wanted again
> Summary: A removal R on thing A, carried by a rotation of O (on T's roster) whose holder A is not, reaches T's readers in T's walk (O's public key record) and is held, then dropped whole with A's certificates at the next pass end, since nothing a node holds "needs" A (spec/history.md §12 What a held thing needs names no carried lowering); O's keyset still counts held without it, so nothing names R again and the stolen key's later write shows.
> Priority: normal
> Tags: security, engine, spec, tests

**Failing test.** osis-sync `reach::a_reader_holding_a_removal_on_the_path_logs_it_in_the_unit` (ignored on this issue) fails at "deep true: node 1 holds the removal" (core/sync/tests/it/reach.rs). The world: X's group O writes T, X's group A writes O, K's account writes A; Eve reads A and T; Carol keeps T unread; Alice (T's admin) meets only Carol. X removes K from A (meeting only Eve), which rotates O carrying R; K then writes T through [A, O].

**Checked** (`OSIS_SYNC_TRACE`, a probe of each node's keysets and certificates at the end):
- Before K writes, R reaches every node of T: Eve logs its walk copy under T's thing unit unstamped, Carol (a stub holder) pulls it and logs her own, Alice pulls it from Carol; at each it is must-hold, named by O's new keysets' carried lowerings (O's public key record, in T's walk).
- Alice rotates T leaving K out. When T's complete pass ends at Alice (`PASS_WAIT_MS` later), `Engine::settle_needs` drops R and the other commits on A (A is outside her node closure and nothing in `retention/needed.rs` needs it); R's verdict moves to unjudged in the same step. Carol drops it on Alice's head move.
- At the end Alice's O keysets of epoch 4 still list R among their lowerings, but `Engine::carried_lowerings` skips a carried commit whose header is not held, so T's certificates no longer name R and nothing fetches it. Eve still logs her copy; others pull and drop it.
- The same world with A on T's roster passes (`reach::a_reader_holding_a_removal_of_a_holder_logs_it_in_the_unit`): A is then a holder on T, so needed, and R is A's current key commit.

**Cause.** Not a store or sync judgement bug, and not a judgement that later changes: the thing-needs rule drops what the walk requires. Two gaps:
- spec/history.md §12 What a held thing needs (and `retention/needed.rs`) has no need for the things a held keyset's carried lowerings write on (spec/keys.md §5 Carried lowerings), though T's certificates require them.
- A keyset is held only with every lowering it carries (spec/keys.md §5 Held keyset), yet O's keyset still counts after R went; were it to pend, wanting R back is convergence's want by dependency (notes/convergence-design.md, Faces).
