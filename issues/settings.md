# Settings: one private place per account and per node
> Summary: Settings are ordinary aspects on things only the account's nodes read. Core's per-node settings are built (entries keyed by node thing on the account, `caps^.0`); the app's per-node settings, an account settings thing, windows and theme are not, and must use one shape with core's. Tess: `clients^.0` stays node-local, against her direction that per-node settings sync?
> Priority: low
> Tags: api, app, kit, spec, tess-call

## Principle
A setting is an aspect on a thing only the account's nodes read. Privacy and sync come from where the thing sits; there is no settings protocol, store or merge rule. Per-node settings sync among the account's nodes by default, so a node's siblings can read and change them.

## Built (core)
A node's settings are its node thing's entries, keyed by it, on the thing its node thing's `settings^.0` names (the account A; spec/sync-set.md §1, `schema/core.osis`): `caps^.0` is `map<weak, caps>` there, written by A's admins, read by `Engine::caps`. They are not on the node thing N: A's write grant on N would close a key cycle (N holds admin on A).

## `clients^.0`
`clients^.0` stays on the node thing, read by no other node: an entry makes the node sign as N for the thing it names, so a sibling writing it could name N itself, or another account of a linked node, and have N sign as it. Options: (a) keep it node-local (a remote node cannot authorise clients); (b) sync it with the others, once a node can act for an entry only through the thing that wrote it (`Osis::act_as` confined to paths starting at that thing), which is not built.

## To build
- App per-node settings in core's shape (entries keyed by node thing on A, or one thing per node reached from A): pick one shape for core and app, never both.
- An account settings thing, minted with admin A in the account's creation transaction and named from A; `ui:theme.0` and `ui:mode.0` move there from home (libs/kit/src/facets/look.rs).
- Windows: each its own thing, held by the node thing, read by no other node (libs/kit/src/store.rs `window` mints them with admin home today).
- Reading: this node's value, else the account's, else the caller's built-in default, with one listener over both levels; writes are ordinary `at(tid, key)` calls (to pass notes/api-design.md).
- A removed node's settings go with it; a removed node reads built-in defaults.

## Tests (what users observe)
- A setting written on one node reads on another node of the account, and on neither through a peer of another account sharing a thing with it.
- Resolution node, then account, then default; the listener fires on a change at either level, not on a write hidden behind the node's value.
- A window's content reaches no other node; two windows on one node keep separate state.

## Recommended decision (coordinator to confirm)
(a) now, (b) once `act_as` confined to paths from the writing thing is built (issues/act-as-several.md). The end state is Tess's direction (per-node settings sync), so nothing to ask. Remove `tess-call`.
