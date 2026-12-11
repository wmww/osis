# Privacy
> Summary: Low priority: where every privacy concern of networking and sharing goes, so sync does not design for it yet. Who learns this node's IP (settings: strangers only through relays, one chosen relay for everything), open audiences learning IPs. Today any positive action counts as IP consent (spec/sync-transport.md §3). Two defaults are built the reversible way while Tess decides: dial hints published, and a node keeping S in a blind store showing its filter to every connection. Don't spend effort here until asked.
> Priority: low
> Tags: transport, sync, security, tess-call

- **IP settings**: who learns this node's IP, e.g. strangers only through relays, or tunnel everything through one chosen relay.
- **Open audiences**: with dial entries readable wherever a node lists one, everyone holding a public or bearer-read link learns the node's IP; so do holders of a link and readers of a profile with dial hints.
- **Clients see the node's connection count**: `status().connected` through the client port counts the connections that are a source of a thing the client may read (notes/client-port.md, Status), roughly how many of its nodes are online; a boolean would tell it enough.
- LAN discovery announces a transport key fresh per network join, never the dialable key (spec/sync-transport.md §4).
- **A node serving data it cannot read** shows every connection how many units it holds (its filter's size, spec/sync-opens.md §5) and "I keep this one" to anyone holding a credential of it. On the one listening key (spec/sync-transport.md §5) this ties what a node keeps in a blind store to the key its contacts know it by.
- **A node keeping data in a blind store learns who keeps what** (accepted, Tess): a node holding a thing sync-only learns the granting account and which accounts' nodes open it there (notes/sync-unread.md), and that two units it holds share a blob. Guarantees that a node learns nothing about the nodes it syncs encrypted data with may be more than is reasonable to provide.

## Defaults built the reversible way (for Tess)
- **Dial hints** (spec/links.md §2 First contact, spec/sync-set.md §1, spec/wire.md §10): every node keeps its entry in `dial.0` on each thing its node thing's `dial_on` names (an account's node on the account and its profile; `Engine::publish_dial`); links carry the sharer node's relays and configured addresses. Options: which nodes a profile lists; hints off by default.
- **A node keeping S in a blind store shows its filter to every connection** (spec/sync-opens.md §5 Filter; spec/sync.md §2 What a connection shows): anyone holding S's public values learns it keeps S (a face of issues/blind-store-learns-past-promise.md). A policy limiting whom it syncs with (spec/sync-opens.md §1 Policy) hides it from the rest.

## Question for Tess
Asked once with the privacy group: issues/roster-shown-past-promise.md (Question for Tess). The two defaults above are its last part.
