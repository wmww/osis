# Privacy: who learns addresses and what a node keeps
> Summary: Who learns a node's IP address, and what connecting to it shows. Nothing to build until Tess asks; two defaults are built so that changing them is cheap.
> Priority: low
> Tags: transport, sync, security, tess-call

Today any positive act toward a node is consent to show it this node's IP (spec/sync-transport.md §3).

- **Open audiences**: whoever holds a locator of a public thing, or reads a profile that lists a node, learns its address.
- **Whoever knows a node's dialable key** (its contacts, whoever followed its links or dialed it at a public address, its relays) tells by the answer to an announcement that it is on a LAN they share, without dialing it. A secret that goes with the key in `dial.0` and links alone would shut out those who only dialed it.
- **A node keeping data in a blind store** shows each connection how many units it holds, and "I keep this one" to whoever has a role on it. With one listening key, its contacts can tie that to it. It also learns which accounts open a thing there (accepted by Tess).

## For Tess: two defaults
Asked as the last part of issues/blind-store-learns-past-promise.md.
- **Dial hints are published**: each node keeps its entry on the account and its profile, and links carry the sharer's relays and configured addresses. Options: choose which nodes a profile lists, or none by default.
- **A blind store shows its filter to every connection**, so anyone with a thing's public values learns that the node keeps it. A policy limiting whom it syncs with hides it from the rest.
