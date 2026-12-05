# Core implementation

Much of this is still TODO.

## Terms
These build on the concepts in [abstract-model](abstract-model.md). They are used within core, but generally shouldn't leak to the API or apps. 
- **Sync unit** (of a thing): its closure, except only references to things it has at least read on are considered.
- **Peer:** another node a node syncs with directly.
- **Relay:** forwards a connection's encrypted data. Stores nothing, and is not a node.
- **Actor chain:** starts with the commit's signer and ends with the thing being acted on. Each actor holds at least `write` on the next.
- **Part:** TODO
- **The public:** TODO
- **Creation record:** TODO
- **Mint admin:** TODO
- **Dependent thing:** TODO
- **Independent thing:** TODO
- **Stub:** data held in a sync unit about a thing, without including the thing's data/closure.
- (this list is incomplete)

## Sync
TODO

### Stubs
Where a strong reference would sync a target's closure along with the referrer, a weak reference syncs a stub. A stub contains information needed to sync a thing, without most of its data or closure. If a strong ref is written to something a node only syncs as a stub, that node (and any that sync the strong ref) begin syncing the target using the stub. If no syncing node syncs the target (in full or its stub) the ref remains dangling until one does.

## Scale
osis should have reasonable scaling properties in all dimensions for which that is practical. In particular multi-GB values should work, maps should be able to have millions of keys, one thing should be able to reference millions of things, etc. There should be a minimum of runtime, memory, storage, etc gotchas. Rewriting values should not lead to permanent storage growth beyond what's required by preserved history.

## Arbitrary values
osis is a highly generalized system. People, agents and orgs will use it in many different ways, many of which we have never foreseen. Nevertheless, it must behave reliably and-if not perfectly-at least *predictably*. With this context, any arbitrary threshold, grace period, etc becomes suspect.

There are exceptions. For example if two strategies are equally correct, but both have unacceptable performance characteristics in some situations, an arbitrary cutoff may switch between them. And in some rare cases there's no clear "correct" solution, so an arbitrary value gets selected as reasonable.

A useful razor when reaching for an arbitrary value is: what happens if the value is changed to 0 or infinity? If both would be incorrect, why is the arbitrary value always correct? If  one or both would be correct, why is the arbitrary value needed? Remember being correct most of the time is no better (and in some cases worse) than being incorrect all of the time.
