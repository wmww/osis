# A keyset carrying a lowering the node judges invalid never arrives
> Summary: A held keyset needs the grant writes of every commit it carries, but the keep rule drops a role commit giving nothing, so an honest keyset carrying a lowering this node judges invalid counts as not arrived for good, at other nodes and at its own rotator.
> Priority: normal
> Tags: security, keys, perm

spec/crypto.md §4 Held keyset: a keyset counts as not arrived until the node holds the grant writes of every commit it carries (engine `Core::carried_held`, via `ix.held.grant_commit`). spec/permissions.md §5.1 What a node keeps: a grant write the walk does not apply gives nothing and goes once no entry keeps it (`Core::judge_gives`), and no node keeps an entry of a body it judges invalid in its own store. A carried certificate copy of an invalid lowering is such a body.

Shape (found by reading, no test yet): H removes admin A from M. A, removed, lowers V on M. D, an admin of M that has not got H's removal, applies A's lowering and rotates M, so D's keyset carries it. At a node N holding H's removal, A's lowering applies nowhere, gives nothing and drops; D's keyset never arrives at N. Nothing seals to it, finds a box stale by it or descends through it there, so a party D's rotation removed for real is still sealed to at an older keyset of M until something else rotates M. D itself drops the lowering once it gets H's removal, and its own current keyset stops being held.

Fix direction: a held keyset's carried lowerings are kept while the keyset is (the carried-lowering seed of notes/evidence-derivation.md, issues/engine-evidence-trails-model.md), whatever their validity, charged to the keyset. Check with a test of the shape above first. issues/forks.md rule 2 needs the same for contested lowerings.
