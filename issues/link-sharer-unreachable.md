# A link names its sharer with no address
> Summary: A link lists its sharer node by its relays only (spec/wire.md §10), and the product has no relays, so the sharer's URL is an empty `peer://`: a redeemer with no LAN route and no other configured node holding K cannot redeem (`chat join LINK`, `link redeem` fail "could not confirm this link yet") while the sharer is up. Should a link reveal the sharer's addresses, or must making a link involve a relay?
> Priority: normal
> Tags: sync, osis, cli, tess-call

Seen in a dogfood smoke pass: A, B, C chat peer to peer, each daemon `--dial`ing the others. A's `chat link` lists A as `peer://#<A's key>`, then B and C (A's configured addresses). D's `chat join` fails at A at once (`unreachable: peer://`), B and C answer Head for K's sync ID with Error 13 (they hold the chat, not K), and D gives up; with `--dial <A's address>` it joins. A one-shot `chat join`/`link redeem` runs with LAN off, so even on one LAN a sharer known by key alone is not found.

The sync harness builds links with the node's public addresses and relays (`World::make_link`, `World::locator`), so its tests redeem links the product never makes; whichever option, the harness should build links as the product does.

**Question for Tess**:
1. A link lists the sharer's full `peer://` URL (global addresses and relays, as its `dial.0` entry does): whoever holds the link learns the sharer's addresses.
2. Relays only, as now, and making a link requires a relay or a node keeping K unread that the link lists.
