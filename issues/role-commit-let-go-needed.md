# A role commit let go as giving nothing is needed later
> Summary: spec/permissions.md §5.4 What a node keeps lets a role commit giving nothing go once no entry keeps it, but later judgements need some of them: a held keyset carrying a lowering this node judges invalid never counts as arrived (a removed party stays sealed to), and a grant write a lowering dropped stays lost once a later commit voids that lowering. One cause: the keep rule decides on today's verdict, and nothing brings the commit back when the verdict or a consumer changes.
> Priority: normal
> Tags: security, keys, perm, engine, sync

A face of issues/diverged-while-held.md.

The rule: a grant write the walk does not apply gives nothing and goes once no entry keeps it (`Core::judge_gives`; past its bringer's budget, spec/sync-store.md §5 Peer budget), and no node keeps an entry of a body it judges invalid in its own store. Keeping every such write instead hands a hostile writer unbounded storage (compare issues/dispute-writes-kept-uncharged.md, the kept side of the same rule). The fork filter reads carried lowerings too, and keeps a durable filtered set for what it no longer holds (notes/forks-design.md, Build state).

## A keyset carrying a dropped lowering
spec/crypto.md §4 Held keyset: a keyset counts as not arrived until the node holds the grant writes of every commit it carries (engine `Core::carried_held`, via `ix.held.grant_commit`). A carried certificate copy of an invalid lowering is a body the keep rule drops.

Shape (found by reading, no test yet): H removes admin A from M. A, removed, lowers V on M. D, an admin of M that has not got H's removal, applies A's lowering and rotates M, so D's keyset carries it. At a node N holding H's removal, A's lowering applies nowhere, gives nothing and drops; D's keyset never arrives at N. Nothing seals to it, finds a box stale by it or descends through it there, so a party D's rotation removed for real is still sealed to at an older keyset of M until something else rotates M. D itself drops the lowering once it gets H's removal, and its own current keyset stops being held.

Direction: a held keyset's carried lowerings are kept while the keyset is (the carried-lowering seed of notes/evidence-derivation.md, issues/engine-evidence-trails-model.md), whatever their validity, charged to the keyset. Check with a test of the shape above first.

## A grant write that later gives
Some let-go role commits give later without any side being chosen: a grant write a lowering dropped, once a later-held commit voids that lowering; a grant write whose writer's own grant arrives after it was let go. Only a side choice pulls anew (`Engine::choose`).

Wanted: a role change that can turn a let-go write valid (any grant newly applied or lowering newly void on its thing) fetches it again (spec/sync-judgement.md §3 Dropped bodies: "valid again, the body counts missing and is fetched"). A test: lowering L drops b's grant g at a reader past b's budget, then the mint admin's removal of L's author (earlier point) arrives; g must apply.
