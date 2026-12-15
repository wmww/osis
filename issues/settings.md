# Settings: one private place per account and per node
> Summary: A setting is an aspect on a thing only the account's nodes read. Core's per-node settings are built so; the app's are not, and should take one shape with core's. Who may act through a node (`clients^.0`) stays on the node.
> Priority: low
> Tags: api, app, kit, spec

There is no settings protocol, store or merge rule: privacy and sync come from where the thing sits. The account's nodes can read and change each other's.

**Built**: a node's `caps^.0` is an entry keyed by its node thing on the account, written by the account's admins (spec/sync-set.md §1). It is not on the node thing: the account's write on that would close a ring of keys.

**`clients^.0`** stays on the node thing, read by no other node. An entry makes the node sign as itself for the thing it names, so a sibling writing one could sign as it. Tess wants per-node settings to sync. That can follow once a node acts for an entry only through the thing that wrote it (issues/act-as-several.md).

**To build**
- The app's per-node settings in core's shape, one shape for both.
- An account settings thing, minted with the account and named from it. `ui:theme.0` and `ui:mode.0` move there from home.
- Windows held by the node thing, so no other node reads them. Today they are minted with admin home.
- Reading: this node's value, else the account's, else a built-in default, with one listener over both levels.
- A removed node reads built-in defaults.

**Tests**: a setting reads on another node of the account and never through a peer of another account; the listener fires for a change at either level, unless the node's own value hides it; two windows keep separate state.
