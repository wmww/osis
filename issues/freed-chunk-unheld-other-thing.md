# A freed chunk not held is deleted at stores unchecked
> Summary: A freed link to a blob the node holds is used only when the blob is its thing's piece by its salt (spec/crypto.md §6); a chunk not held is judged without its bytes, so a hostile writer of t1 framing a t1 node whose child is t2's chunk makes an honest writer of a unit carrying both t1 and t2 delete t2's chunk there once t1's body drops.
> Priority: normal
> Tags: engine, spec, security

- Cause checked by model, not engine run: held-model `spec_freed::freed_judgment_random_worlds` finds such deletes (P3 asserts only the held case); osis-engine `retention::freed::judge` (`None if f.leaf`) takes a chunk not held as freed.
- Needs: a unit whose scope holds both things, the deleter holding the t1 node but not the chunk, a hostile writer of t1. Before per-blob delete keys went the store refused it (commitments under the thing blind).
- Options: fetch a chunk before deleting it (a dropped value's bytes downloaded to delete them; notes/chunk-links.md wanted only node blobs); a Delete item names the piece salt and the store checks it against the prefix (a store-side check again, cheap; the salt is pseudorandom to the store); delete only chunks held (reclaims nothing a deleter lacks).
