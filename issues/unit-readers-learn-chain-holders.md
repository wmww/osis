# A unit's readers learn the holders on its chains
> Summary: A sync-only cut names the holders on its unit's chains (notes/stubs.md), so a reader of the unit learns those holders of the target, its own chain alone; a strict reading of spec/sync-store.md §2 What a sync holder learns (what a node not reading data learns) forbids that.
> Priority: low
> Tags: tess-call, sync, spec

A face of issues/roster-shown-past-promise.md.

spec/sync-store.md §2 What a sync holder learns bounds what a node that cannot read data learns of its role holders. A reader of a unit whose chain to X runs through sync hops learns the holders on that chain from X's sync-only cut, never X's other grants. Either the requirement is read as allowing its own chain's holders, or the chain needs another way to be found (notes/stubs.md, Rejected: testing the claim keys of every holder whose keys the node holds).
