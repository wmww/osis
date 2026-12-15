# A caller acts as what its transport gives
> Summary: What a call acts as follows from where it comes from: the node itself, or a client's thing. Wanted: `Osis::act_as(thing)` public, for any thing the node holds roles on, and client credentials that name the thing they act as.
> Priority: low
> Tags: api, osis, security

`act_as` is crate-private, for the client port (notes/client-port.md §3). To make it public every call must honour it: sharing and sync calls, whose engine flows act with the node's authority, and text sessions, whose idle save keeps no acting thing. A second account on one node is then a flow over it. Thin clients' sharing calls (issues/cli-proxy.md) and synced `clients^.0` (issues/settings.md) wait on this.

**Credentials**: each names what it acts as, the node itself included if its user chooses. By default a local socket acts as the node, and a network listener only as things the client proved. A bearer secret inside TLS is enough: the node made it, and signing with another key would add nothing.
