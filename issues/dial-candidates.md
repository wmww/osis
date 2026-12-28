# What a node dials: addresses that lead nowhere or at a victim
> Summary: A hostile writer of a dial list can aim every node that reads it at one address, as a node takes every entry others list. And a node keeps dialing addresses that lead nowhere.
> Priority: normal
> Tags: sync, transport, security

- **No limit on others' entries**: `Engine::dial_peers` takes all of `dial.0` on what the node reads. Listing many keys at one address makes every reader dial it; listing another node's key at many addresses makes readers try each before its real one. Missing: a rule for which candidates are worth dialing.
- **An empty `peer://`** names no route with the LAN off, yet is dialed at every redial, and first where the peer is also known by a real address. It should be no candidate, or the last.
- **Discovered nodes that left stay candidates** (up to `DISCOVERED_KEEP`), and every link followed anew redials all quiet ones: on a busy LAN the slots fill with dials to gone nodes, and `contact add` once took 30 s to find its node.
- **Proved to for nothing**: a peer that takes every connection and answers nothing is dialed again each `REDIAL_MS` once the stall closes it, and sent this node's proofs, 2.6 KB against the 55 bytes of its Hello: 7 MB a day each. osis-sync's `bent::one_bend_plain` and `two_bends_plain` leave this case out of their bound on what honest nodes send. Missing: a wait that grows with each connection the peer let stall before it proved anything. The test's bound of 6 times is a guess and too low: `OSIS_SYNC_START=623134589981 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored bent::one_bend_plain` fails ("2904268 bytes more sent and 390 more kept, for 13648 more of the hostile nodes'").
- A dial hint to a peer that never answers made the sync harness storm once. Not traced.
