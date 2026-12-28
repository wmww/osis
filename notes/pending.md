# Pending: how long a node keeps what it cannot judge
> Summary: The one rule for a pending commit (kept exactly while something that stands by it would bring it again, whatever it waits for), how it is built, where it is not followed. Its model, `Unjudged`, is retired (notes/testing.md, Models).

## The rule
A pending copy is a cache of what its **carriers** would bring again. It is kept exactly while a carrier stands: an entry in the store, a source showing it, a report, the node's own verdict that it must hold the commit (spec/commits.md §4 Pending storage). With none, the copy counts as never received, with no marker.
- Dropping a copy that a carrier still offers makes the node fetch it again: a storm. Keeping one that nothing offers keeps it for good, since nothing will ever say to drop it.
- **A carrier must be grounded** in someone's judgement that the commit belongs: a writer standing by its entry, or a store keeping what writers stamped. Holding something one cannot judge grounds nothing. Otherwise two readers show each other, for good, what neither can judge. So a node's own entry of such a commit stands only for a grace, and its copy is never shown.
- **What it waits for does not matter.** Keeping a copy only where a showing source could also supply the missing input fails: a local input has no supplier, and the copy is dropped and fetched for good.

A hostile source keeps a reader's copy as long as it shows the entry. Dropping it would only mean fetching it again.

It may wait for what sources have (its author's record, keys or grant, a word where those keys were replaced, a role commit its header names, pages), or for this node: the clock, its thing entering the node closure, an open or an upgrade.

## How it is built
- **Carrier rows** (`apply::carriers`): a verdict per commit forgets an uncarried copy at the transaction's end.
- **The grace**: an own entry of a commit still pending leaves once the passes in flight when it came have ended. It only saves fetching the blob again. It is memory only, so a restart shortens it.
- **Outside the node closure**: a part on a thing the node does not hold, though it holds its record, has no carrier and goes after the grace: a source showing it under a unit shows the strong that brings the thing in there too, so a pass that ended without one brings none. The blob stays for the commit's other parts. When the thing enters, its unit is pulled anew.
- **At quiet** a node pends only on a local input not at hand (`Engine::pends_at_quiet`, which both worlds check).

## Where it is not followed
A commit this build cannot read is kept until an upgrade, and shown to others, though its writer withdrew it. spec/versioning.md §2 asks nodes to relay what they cannot read; the rule would say: while a grounded source stands by it. Question for Tess: issues/parked-kept-for-good.md.
