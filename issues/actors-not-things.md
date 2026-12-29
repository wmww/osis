# Actors are not things
> Summary: Make actors their own non-thing entity with fixed and managed kinds, so every thing (the node root included) is an ordinary thing that may own zero or more managed actors.
> Priority: normal
> Tags: spec, data-model, perm, keys, engine, sync, api, osis

On this branch an actor is a restricted kind of thing: it has a `tid`, can hold aspects under keys derived from itself, cannot expire, and ignores every grant written on it. That splits things into two unconvertible kinds against "all things are made of the same stuff", and leaks actor-vs-thing checks across spec, core and the API.

## Direction
Separate **actors** from **things** so there is one kind of thing and one concept of an actor whose kinds are specified in one place:

- **Things** are all ordinary, the **node root** included. Every thing has a mint admin (an actor), may hold aspects and grants, and may expire. A node root is an ordinary thing minted with the node's own fixed actor as its mint admin.
- **Actors** are not things: an actor is a key identity with an ID distinct from a `tid`, its own creation record and **key unit** (initial level keys and successions), no aspects and no grants on it.
- **Grants** live only on things, and point only to actors. Holding a role on a thing lets a node act as any managed actor that thing owns, at that level.
- **Kinds of actor**, kept in one place rather than scattered across the spec and code:
  - **Fixed** (no backing thing, no `of` commitment): level keys never rotate; successions are bad input. Covers a node's own identity, links, and the public (issues/public-as-normal-actor.md).
  - **Managed** (`of = hash(thing's tid, salt)`): tied for life to one backing thing. Its seeds live encrypted on that thing (`actor.0`, `seeds.0`) and rotate when roles on it change.
- **Ownership**: a thing starts with no actor and may own zero or more managed actors (normally zero or one), added or closed and removed at any time.

## What changes
- **Types and wire (`osis-base`, `osis-crypto`, `osis-commit`, `osis-proto`):** separate actor IDs from `Tid` (or clearly typed actor records/units distinct from things); drop the actor-as-thing creation-record special case (`expires` disallowed, mint-admin-less thing).
- **Node root (`osis-engine`, `osis-sync`, `osis`):** mint the node root as an ordinary thing whose mint admin is the node's fixed actor. Drop "an actor's own content" derived-key special cases (spec/keys.md §2) and "grant writes on an actor count for nothing" (spec/actors.md §1, spec/validity.md §1.4).
- **API and `libs/account`:** grants take and return actors; helpers on things read a thing's managed actor(s) where held. An account stays two ordinary things (device grants + managed actor on the account, home minted with that actor for blind stores), with no third half-thing.
- **Spec and notes:** update `spec/actors.md`, `spec/data-model.md`, `spec/permissions.md`, `spec/keys.md`, `spec/sync-set.md`, `notes/actors.md`, `notes/accounts.md` once built.

## State of the build
osis-base to osis-keys, osis-proto and the vectors are built so and pass. The library of osis-engine compiles without a warning; **none of its tests compile, so nothing in it has run**. All above it does not compile. spec/ describes the end state but for what is listed last.

**Records** (spec/wire.md §3, `osis_commit::Record`): what proves itself is one kind of object: a thing's creation record, an actor's, a succession, and what a succession tells. Each goes in a record blob of its own. So `told` is an entry like any: who syncs the key unit holds it while `State::key_unit` lists it, and asks for it as for any entry it lacks. That is the one rule for all, those behind the actor included.

In the engine:
- `core/engine/src/actors.rs` holds actors' records, successions and `told`, and lets go of what nothing here is held for (`actors::settle`). `Held` (engine/held.rs) has things and grants alone.
- `Engine::root` is the node root, `Engine::node_actor` the node's actor (`State::me`).
- A rival of keys is a `Taking` with no thing, and the `KeyFork` notification.

Left, in order:
- **osis-engine's tests**: `tests/it/common/{world,ear}.rs` first. World's names are to be things or actors, each looked up as what it is; the ear reads successions and `told` from the records served, no more from commits. `Engine::key_unit_shown` and `succeed_naming` replace what tests used of commits.
- To be looked at there, none of it run:
  - A thing minted with an actor and held from the node root is written by two identities, so in two commits. `Engine::hold_where_it_lives` always holds from the node root.
  - A succession stamped too far ahead stays loose: whether the loose table wakes for it when its time comes.
  - `actors::settle` drops an actor nothing names only while no pass is in flight.
  - `told` stands twice in a store, in the engine's row and in its blob's bytes. `RecordBlobs` could keep the blob's key and make the blob again, as commits do. A loose one is held in memory, up to 4 MiB.
- **`told`**: test a revoker lost after reaching an outsider alone, and that an outsider's store does not grow by it with the number of successions.
- **osis-sync**: `Unit` is an enum, `Keys` of an actor; key units carry records alone (`Engine::unit_records` gives `RecordId`s, `seal_record` takes one); `Certificates` has `commits`, `records`, `pieces`, and may show records alone; what a role commit lacked is `apply::Lack`.
- **osis, libs, cli, kit, app**: calls take the node root or an actor, each only the one it means.
- Notes that say `node root` for whom a node acts as (notes/engine-roles.md, notes/engine-store.md among them); spec/sync-*.md, spec/validity.md §1.4 and spec/links.md where they still speak of an actor's tid or creation record; spec/actors.md §7 Told by the record it now is, and cut.
