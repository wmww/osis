# Client port: what is left
> Summary: The API over a connection (notes/client-port.md) is built. Left: a build without a store, sharing calls and schemas for thin clients, stalls and deadlines.
> Priority: low
> Tags: api, cli, proto, transport, security

- **A build without a store** (Tess: a default `store` feature on `osis`): the crates up to transport and the port client. `Inner` holds an engine, so the socket client's scratch store goes first, and each method's local arm moves behind the feature.
- **Sharing calls** (`grant`, `leave`, `make_link`, `wait_synced`) are the node's only: they act with its authority (issues/act-as-several.md).
- **Schemas**: only the node registers them, so a client's write reaches it untyped. Needs schemas per session.
- **A revoked client's thing stays**, with its secrets.
- **Stalls**: one worker serves every connection, and a big write holds the engine lock throughout.
- **No deadline on a call**: a node that trickles bytes holds the caller. A deadline must not fail an honest large reply on a slow link.

Not checked since c77e6dc4ed.
