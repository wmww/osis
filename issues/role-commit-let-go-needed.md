# A role commit let go as giving nothing is needed later
> Summary: spec/permissions.md §5.1 What a node keeps lets a role commit giving nothing go once no entry keeps it, but later judgements need some of them: a held keyset carrying a lowering this node judges invalid never counts as arrived (a removed party stays sealed to), and a grant write a lowering dropped stays lost once a later commit voids that lowering. One cause: the keep rule decides on today's verdict, and nothing brings the commit back when the verdict or a consumer changes.
> Priority: normal
> Tags: security, keys, perm, engine, sync

A face of issues/diverged-while-held.md.

The rule: a grant write the walk does not apply gives nothing and goes once no entry keeps it (`Core::judge_gives`; past its bringer's budget, spec/sync-store.md §5 Peer budget), and no node keeps an entry of a body it judges invalid in its own store. Keeping every such write instead hands a hostile writer unbounded storage (compare issues/dispute-writes-kept-uncharged.md, the kept side of the same rule). issues/forks.md rule 2 needs contested lowerings kept the same way.

## A keyset carrying a dropped lowering
spec/crypto.md §4 Held keyset: a keyset counts as not arrived until the node holds the grant writes of every commit it carries and every cause its left-out records record (engine `Core::keyset_names_held`, via `ix.held.grant_commit` and `Core::cause_held`). A carried certificate copy of an invalid lowering is a body the keep rule drops.

Shape (found by reading, no test yet): H removes admin A from M. A, removed, lowers V on M. D, an admin of M that has not got H's removal, applies A's lowering and rotates M, so D's keyset carries it. At a node N holding H's removal, A's lowering applies nowhere, gives nothing and drops; D's keyset never arrives at N. Nothing seals to it, finds a box stale by it or descends through it there, so a party D's rotation removed for real is still sealed to at an older keyset of M until something else rotates M. D itself drops the lowering once it gets H's removal, and its own current keyset stops being held.

Since causes are names (spec/crypto.md §4 Held keyset, Key access), a dropped cause stalls more than a keyset of M:
- An epoch of A whose keyset records a cause that later applies nowhere (its author lowered concurrently: LeftOut's `HasInv`) waits for good, with every epoch listing it; current falls back to the epoch before, which costs a rotation where that one is blocked.
- A grant write recording such a cause, or boxing a keyset that carries such a lowering, is never taken in for keys: where it began its holder's standing, the holder is sealed nowhere until an admin grants it again. Nothing re-keys it (the record counts nowhere). An honest holder locked out of A's new epochs, triggered by a removed party's raced write.
- LeftOut.tla holds a void cause (`hc` keeps c after i), so `Live` passes there; the engine's keep rule drops it. The model should drop it too, or the cause should be kept.

Direction: a held keyset's carried lowerings are kept while the keyset is (the carried-lowering seed of notes/evidence-derivation.md, issues/engine-evidence-trails-model.md), whatever their validity, charged to the keyset. Check with a test of the shape above first.

## A grant write that later gives
Some let-go role commits give later without any side being chosen: a grant write a lowering dropped, once a later-held commit voids that lowering; a grant write whose writer's own grant arrives after it was let go. Only a side choice pulls anew (`Engine::choose`).

Wanted: a role change that can turn a let-go write valid (any grant newly applied or lowering newly void on its thing) fetches it again (spec/sync-judgement.md §3 Dropped bodies: "valid again, the body counts missing and is fetched"). A test: lowering L drops b's grant g at a reader past b's budget, then the mint admin's removal of L's author (earlier point) arrives; g must apply.
