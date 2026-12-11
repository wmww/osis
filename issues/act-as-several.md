# A caller acts as one thing: the node's, or what its transport gives
> Summary: One cause: what a call acts as is fixed by where it comes from, never named by the caller. The `osis` API acts as the node thing (`author()`) in process; through the client port the transport decides (a unix socket: the node itself; a bearer secret: a client's thing minted for it). Wanted: `Osis::act_as(thing)` public and honoured by every call (any thing the node holds roles on, `author()` the default), and client credentials that name what the client acts as (default: a socket as the node itself, a localhost or network listener only as things the client authenticated for). The thin clients' sharing calls (issues/cli-proxy.md) and synced `clients^.0` (issues/settings.md) wait on it.
> Priority: low
> Tags: api, osis, security, tess-call

## Acting as any thing
`Osis::act_as` exists crate-internal for the client port (notes/client-port.md §3). To make it public, every call must honour it: the sharing, sync and process-wide calls (the engine's grant and lower flows act with the node's authority and take no thing to act as); a text session (`edit_text`), whose idle-commit timer holds a `WeakOsis` that keeps no acting thing, so its merge reads and commits as the node; and `on_fork`, which filters removals by the acting thing's role while `forks` lists by the node's. Pairing a second account into a node is then a flow over it.

## Client credentials
- To build: a credential names the thing it acts as, the main one included if the node's operator chooses.
- notes/client-port.md Rejected ("Thin nodes", phrased as a default) argues from one threat model; machine, transport and the account acted as are independent.

## Recommended decision (coordinator to confirm)
Not Tess's: the vision line the old question quoted ("cryptographically authenticated", vision's Client section) is gone from vision/. A bearer secret inside TLS authenticates whoever the node gave it to, which is all a node can check; signing with a client thing's key adds nothing for a secret the node itself minted. Build credentials naming the thing acted as. Remove `tess-call`.
