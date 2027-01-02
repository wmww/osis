# Clients: what a program that is no node cannot do yet
> Summary: A call acts as whom its connection says, never as one the caller names, so clients cannot share or sync and an app cannot use two accounts on one node. Also left: a build without a store, a revoked client's thing, one worker for all, no deadline on a call.
> Priority: low
> Tags: api, osis, cli, transport, security

How clients work: notes/client-port.md.

- **Acting as an actor one names.** Wanted: `Osis::act_as(actor)` public, for any actor the node signs as, and credentials that name whom they act as. It is private to the crate, as not every call honours it: making links, changing roles and sync act as whatever the node may, and a text session's save on idle keeps no actor. So these are refused to clients, and two accounts on one node cannot be told apart by an app. By default a local socket acts as the node, and a network listener only as actors the client proved.
- **A build without a store** (Tess: a default `store` feature on `osis`): the crates up to transport, and the port's client. The client's in-memory scratch node goes first, as `Inner` holds an engine.
- **A revoked client's thing stays**, with its secrets.
- **One worker serves every connection**, and a big write holds the engine's lock throughout, so one slow call delays all others.
- **No deadline on a call**: a node that trickles bytes holds the caller. A deadline must not fail an honest large reply on a slow link.
