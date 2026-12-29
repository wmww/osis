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
osis-base, osis-crypto, osis-schema, osis-commit, osis-blob, osis-proto, the vectors, osis-perm and osis-keys are built so and pass; spec/ describes the end state. osis-engine and all above it do not compile yet. Left, in order:
- **osis-perm**: a succession's `SuccessionId` stands among commit IDs where words and lists name it (`From<SuccessionId> for CommitId`), as it does on the wire.
- **osis-engine**: `ActorId` for actors. A table of actors' records and successions beside the commits (`Held`, `Moves::gone_successions`), filled from the plaintexts `osis_commit::record_blob` and `SignedSuccession` read, waiting while what they name is not held; then what `apply/validity.rs`, `apply/mod.rs`, `flows/vouches.rs`, `waits/held.rs` and `per_unit/units.rs` ask of `succession.0`, and of an actor that is its own mint admin, goes. The node root is a thing minted with the node's actor (`identity/`). Header lists resolve by the header alone (`Header::resolve`).
- **`told`** (spec/actors.md §7): held and asked for while the set its succession gives is current on some line, by whoever syncs the key unit; then dropped. Test the case of a revoker lost after reaching an outsider alone, and that an outsider's store does not grow by it with the number of successions.
- **osis-sync**: `Unit` is an enum, `Keys` of an actor; `Certificates::actors` carries key units in an Ended or a Show.
- **osis, libs, cli, kit, app**: calls take the node root or an actor, each only the one it means. The notification `key_fork` is a kind of its own.
- Notes that say `node root` for whom a node acts as; spec/sync-*.md, spec/validity.md §1.4 and spec/links.md where they still speak of an actor's tid or creation record.
