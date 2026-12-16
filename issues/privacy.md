# Privacy: who learns addresses and what a node keeps
> Summary: Who learns a node's IP address, and what connecting to it shows. Nothing to build until Tess asks; two defaults are built so that changing them is cheap.
> Priority: low
> Tags: transport, sync, security, tess-call, keys-rethink

Today any positive act toward a node is consent to show it this node's IP (spec/sync-transport.md §3).

- **Settings wanted later**: strangers only through relays; everything through one chosen relay.
- **Open audiences**: whoever holds a locator of a public thing, or reads a profile that lists a node, learns its address.
- **Clients** see how many connections are a source of what they read, so roughly how many of those nodes are online. A yes or no would do.
- **A node keeping data in a blind store** shows each connection how many units it holds, and "I keep this one" to anyone who holds a credential of it. With one listening key, its contacts can tie that to it. It also learns which accounts open a thing there (accepted by Tess).

## For Tess: two defaults
Asked as the last part of issues/roster-shown-past-promise.md.
- **Dial hints are published**: each node keeps its entry on the account and its profile, and links carry the sharer's relays and configured addresses. Options: choose which nodes a profile lists, or none by default.
- **A blind store shows its filter to every connection**, so anyone with a thing's public values learns that the node keeps it. A policy limiting whom it syncs with hides it from the rest.
