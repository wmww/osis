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
Every library and binary of the workspace is built so and compiles without a warning. Tests: osis-base to osis-keys, osis-proto and the vectors pass; osis-engine's are being made green; osis-sync's run, all but two pass; the doc examples of `osis` pass. **The other tests of osis, osis-account, osis-chat, the cli, osis-kit and osis-app do not compile yet**, so of those crates little has run.

**Records** (spec/wire.md §3, `osis_commit::Record`): what proves itself is one kind of object: a thing's creation record, an actor's, a succession, and what a succession tells. Each goes in a record blob of its own. So `told` is an entry like any: who syncs the key unit holds it while `State::key_unit` lists it, and asks for it as for any entry it lacks.

Where things are:
- Engine: `core/engine/src/actors.rs` holds actors' records, successions and `told`, and lets go of what nothing here is held for (`actors::settle`). `Engine::root` is the node root, `Engine::node_actor` the node's actor.
- Sync: `Unit` names a thing or an actor; opens finds either by its address (`share::Set::at`, `unit`); a redeem is known by a link's actor or a locator's target (`redeem::Key`). An Ended on an actor is taken where its key unit is held.
- API: `ActorId`; `node_root()`, `node_actor()`, `author()`; errors `UnknownActor` and `NotActing`; a link is known by its actor.
- CLI: an actor argument is an ID, `me`, `node` or `public` (`Ctx::actor`); `whoami` prints the node's actor as `node` and the node root as `root`.

Left, in order:
- **A regression**: core/sync `rest::writers_of_a_ring_that_meet_two_by_two_come_to_rest`. After two nodes meet, both replace the same actor's keys at once, and the rivals stay. Before the split nobody did. Three successions were made then, six now. Untraced.
- **Secrets left behind**: `actors::settle` lets an actor go and leaves the seeds opened of its keys (`kd/`), as it never calls `drop_seeds`. Failing: core/sync `growth::a_thing_leaving_goes_while_its_mint_admins_unit_stays`.
- **core/osis/tests**: about 180 errors, most of them a `Tid` for an `ActorId`. `.node()` was rewritten to `.node_root()` everywhere, so where a test grants to, compares with or acts as `node`, `me` or `party`, it is `node_actor()` or `author()`. To settle first: `common::know` keeps an actor known by holding it as a thing, which no longer means anything. An actor's record goes where no held thing names it and no pass is in flight, so `know` has to have a held thing name the actor, or the harness has to hold a pass open.
- **libs/account, libs/chat, cli, cli/chat, libs/kit, app tests**: then these. The account's stories search stores for the nodes' tids: they are to search for the nodes' actors too.
- The client port between two processes, the cli against a real store and the GUI have not been run.
- Sync by hand: the `--ignored` tests of core/sync (17) have not been run.
- In the engine, to be looked at: `told` stands twice in a store, in the engine's row and in its blob's bytes; a loose one is held in memory, up to 4 MiB.
- Notes that say `node root` for whom a node acts as (notes/engine-roles.md, notes/engine-store.md, notes/client-port.md, the sync notes among them); spec/sync-set.md, sync-store.md, validity.md §1.4 and links.md where they still speak of an actor's tid or creation record.

The split has not made osis smaller yet: from the library of osis-sync up it is even (899 lines in, 898 out), and osis-engine's grew by 255. What went: the `NotActor` error, `LinkId`, the actor kind of unit made from a tid, the lookup of actors among things.
