# What ephemeral should mean
> Summary: For Tess, as vision marks it as a TODO: is ephemeral data ordinary data held in memory, signals included, or data that lives only while somebody is connected? Today values are the first and signals neither. Three faults wait for the answer.
> Priority: normal
> Tags: tess-call, spec, engine, sync, api, ephemeral

**Today** (notes/ephemeral.md): an ephemeral value (`+`) is as a durable one, held in memory by every node that reads the thing, and gone once nobody holds it. An ephemeral signal (`+~`) is passed to whoever is connected now and held by nobody, so somebody who connects a second later never hears of it.

## For Tess: one of three
1. **Leave it**, and mend the faults below.
2. **Signals as values are**: held in memory and listed for as long as the thing's setting says, so that who connects meanwhile hears them. A whole class of commits goes, with its gate, its tables of what was seen, and its limits (`RelayGate`, `MAX_RELAY_BLOB`). The price: under the default of no history a signal would reach nobody, so a ring or a ping needs a short time to live that an admin sets, or is a value. It is fetched instead of pushed, so slower.
3. **Data that lives while somebody is connected.** A thing names keepers, and a node holds it only while it is connected, directly or through others, to a node of one. When a keeper leaves, the data goes at once, with no periodic writes. It replaces `+`, rewriting to stay alive, and the rule on superseded parts. What stands against it:
   - Who the keepers are would be fixed when the thing is made, and vision gives a thing nothing fixed but its tid.
   - Everybody in a connected network learns which keepers are online there.
   - A node that lies keeps a departed keeper's data alive wherever it reaches.
   - A blind store cannot judge it: it would take no such data.
   - Nodes that disagree on who is connected show different things. Modelled: each node has to tell each neighbour the best route that avoids it, n² entries at a node with n peers (`git show a3678cccca:core/test/held-model/README.md`).

I would take 2: it removes a concept and adds none.

## Faults that wait for it
- **A value rewritten often fills a blind store.** Readers forget a superseded write at once and cannot name its entries any more, so these stay at the store until they expire (spec/sync-compaction.md §2 says so). Direction: a node keeps the entry's blob ID while a store shows it, and deletes it there once the newer one is held.
- **A value rewritten whole at the root of an aspect keeps every rewrite** at every node until each expires: 20 rewrites hold 20 commits, at a map key 2. `osis_crdt::ops::replace` writes a reset, and `Fragment::supersedes` refuses a part with one. Direction: write the value without a reset, which a register can. Instead of both: issues/spec-rewrite.md, 24.
- **History of ephemeral data differs between nodes.** Who hears late of the setting that keeps it has dropped what it covers, and does not ask again (engine `history/pairs.rs`, `ephemeral`). And it keeps no reference's target, as durable history does. Both go if ephemeral data has no history.
