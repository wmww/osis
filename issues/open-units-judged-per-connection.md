# Every connection judges every permissions unit
> Summary: As a peer's round is found, a node judges each permissions unit it syncs for that peer, each by a walk up what reaches its actor. So a stranger that connects costs the node its whole set of actors, where finding should cost the smaller side's units.
> Priority: low
> Tags: sync, performance

Read, not measured. `Opens::all_open` (core/sync/src/opens/share.rs) puts every permissions unit in the connection's work, at each new record and each reconnect, and `Opens::reaches` walks from each up through the things that reach it until one is named to the peer. For a peer named nothing the walk ends nowhere. spec/sync-opens.md §4 Cost promises less.

**Direction**: go down from what the peer may be named (`Set::by_actor`) to the actors those things reach. For a peer with no role that is nothing. What a record held open before (`Record::open`) and what the peer names are judged beside it.
