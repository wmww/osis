# bugs-d
> Summary: World traces name nodes by a seed that changes per open, and file lines noted outside a step under whichever node steps next.

- `OSIS_NODE_TRACE` in osis's world heads each line `s<seed>`: no node index, and a restarted node gets a new seed, so telling node 1 from node 0 took a hand probe printing seed -> tid at `World::start`. Printing the node index (and its tid once) in the header would have saved it.
- A `trace::note` made outside a node's step (e.g. in `Status::wait`, polled by the world's drive) is taken by the next node stepped, so it shows under the wrong seed.
- issues/world-call-waits-on-nothing.md stated as traced that the thing was unconnected; a status probe showed it connected with one entry lacking at the store. Probe the wait's own inputs (`SyncStatus` per unit) before chasing opens.
