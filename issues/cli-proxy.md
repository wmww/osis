# Client port: what is left
> Summary: The API over a connection (notes/client-port.md) is built. Left: a build without a store, sharing calls for thin clients, stalls and deadlines.
> Priority: low
> Tags: api, cli, proto, transport, security

- **A build without a store** (Tess: a default `store` feature on `osis`): the crates up to transport and the port client. `Inner` holds an engine, so the socket client's scratch store goes first, and each method's local arm moves behind the feature.
- **Sharing calls** (`set_role` but for leaving, `make_link`) are the node's only: they act with its authority (issues/act-as-several.md).
- **A revoked client's thing stays**, with its secrets.
- **Stalls**: one worker serves every connection, and a big write holds the engine lock throughout.
- **No deadline on a call**: a node that trickles bytes holds the caller. A deadline must not fail an honest large reply on a slow link.

Not checked since c77e6dc4ed.
