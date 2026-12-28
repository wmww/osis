# A caller acts as what its transport gives
> Summary: What a call acts as follows from where it comes from: the node itself, or a client's actor. Wanted: `Osis::act_as(actor)` public, for any actor the node signs as, and client credentials that name the actor they act as.
> Priority: low
> Tags: api, osis, security

`act_as` is crate-private, for the client port (notes/client-port.md §3). Public, every call must honour it: sharing and sync calls, which act with the node's authority, and text sessions, whose idle save keeps no actor. A second account on one node is then a flow over it. Thin clients' sharing calls (issues/cli-proxy.md) and synced `clients^.0` (issues/settings.md) wait on this.

Each credential names what it acts as, the node itself included if its user chooses. A local socket acts as the node by default, a network listener only as actors the client proved.
