# Evidence takes every write on a stated path's grants
> Summary: A commit's evidence holds every grant write on its stated path's grants whatever its order or validity (spec/permissions.md §4 Evidence of a commit), so (1) a certificate blob ranked by its givers' evidence (spec/crypto.md §5) lets a removed holder open later grant writes on its remover's path, (2) a writer of H, where H holds only sync on X, shows H's readers X's grant to H by stating a path through it, and (3) `Engine::cert_ranks` recomputes every giver's evidence on each change: O(givers) walks a change, O(givers²) over a thing's life.
> Priority: normal
> Tags: engine, sync, perm, security, performance

Its leaks are faces of issues/roster-shown-past-promise.md, its cost of issues/work-grows-past-change.md.

The same rule lets a writer without admin grow a unit's storage with grant writes that never apply, and lets a writer stating a path through things no grant joins show its readers a roster that gives no role on its things (both stated in spec/sync-hostile.md §2).

**Leak to a removed holder**: every grant write made after a removal on that removal's path, with its evidence, goes under the epoch the removal superseded, so a holder it removed opens them wherever a source serves it past its `until`, against "learns at most one rotation past what it read" (spec/sync-hostile.md). Honest sources serve a removed holder only up to its epoch's end (spec/sync-opens.md §6), so this needs a store that kept the holder's older proof admissible, or a colluding one. It exposes who holds roles through the remover's chain, never content.

**Cost**: `cert_ranks` is one memo per read thing over every held giving commit (each grant, rotation, re-seal ever held); any change reruns it whole. Counted by osis-sync `holding::cert_rank_walks_grow_with_the_change_not_the_history_spec_crypto_5` (ignored on this issue): one more grant-and-removal after 3 rounds walks 60 giving commits, after 30 rounds 465. Per-commit evidence rows do not fix it: each round's grant and removal joins the evidence of every earlier one.

**Leak to a sync-only holder's readers**: a strict model violation, low because only H's own writers can cause it (stated in spec/sync-hostile.md §2); fix it when a way comes up with no added complexity or other trade-off.
- Shape: T's admin grants G write on D (T's), then signs an invalid body on D stating [T, G]; peer 0 (G's admin, a reader of T) carries G's grant to T and G's record under T's unit. The engine evidence tests show such copies (`evidence/hand.rs`, finding 11).
- Who writes the input: any writer of H (no role on X needed; the path's last hop (X, D) needs only a grant D's admin may write). Who learns: H's readers, the writer among them: who granted H sync on X and along what path, which spec/sync-store.md §2 What a sync holder learns keeps from them.
- Such a body is never valid (sync on X gives no authority through it), so its readers need the grant's writes only to judge it invalid. A fix likely makes a hop through a grant of a sync-only holder bring its sync-only cut only, the body pending or invalid at H's readers; that puts a verdict into evidence of a commit (validity-free by design), so it needs the same care as the read graph's.

**Fix for the removed holder and the cost (one change)**: a commit's rank counts only evidence not causally after it (writes its author could have seen). A removed reader then opens what judged its removal, never later grant writes, and a round adds no work to earlier commits' ranks; a later change voiding the removal reaches the reader by re-seal, as any regained access does. Changes spec/crypto.md §5. Rejected: the rank as a least label propagated over the evidence graph (keeps the leak; large and subtle).
