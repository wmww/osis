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
Everything is built so: every library, binary, test and bench of the workspace compiles, clippy is clean on all, and the default tests of every crate pass. By hand, with real daemons on loopback: an account and a second node, a thing shared with another account, a chat of three by a link, a blind server between two nodes never up together, a team, a node revoked.

**Records** (spec/wire.md §3, `osis_commit::Record`): what proves itself is one kind of object: a thing's creation record, an actor's, a succession, and what a succession tells. Each goes in a record blob of its own. So `told` is an entry like any: who syncs the key unit holds it while `State::key_unit` lists it, and asks for it as for any entry it lacks.

Where things are:
- Engine: `core/engine/src/actors.rs` holds actors' records, successions and `told`, and lets go of what nothing here is held for (`actors::settle`). `Engine::root` is the node root, `Engine::node_actor` the node's actor.
- Sync: `Unit` names a thing or an actor; opens finds either by its address (`share::Set::at`, `unit`); a redeem is known by a link's actor or a locator's target (`redeem::Key`). An Ended on an actor is taken where its key unit is held.
- API: `ActorId`; `node_root()`, `node_actor()`, `author()`; errors `UnknownActor` and `NotActing`; a link is known by its actor.
- CLI: an actor is an ID, `me`, `node` or `public` (`Ctx::actor`), a thing a tid, `home` or `root` (`Ctx::tid`), and one in the other's place is an error that says what to do.
- Tests above the engine: `osis::internals::meet` keeps an actor known, by a role on a thing of the node's; `internals::deliver` carries the actors' records beside the commits.

Left:
- The GUI has not been run by hand.
- Of core/sync's `--ignored` tests the properties were run: all pass but `one_that_goes_on_plain` at one seed, by issues/a-rival-of-keys-lives-on-at-a-store.md. Those by hand were not.
- What a succession tells stands twice in a store, and records that wait are held in memory without a bound: issues/what-a-succession-tells-is-kept-twice.md.

**What came apart with the split**: a succession, what it tells and the commit with its seals came as one, and now each by itself. A rule that reads one has to say what it takes where another has not come. Two such faults were found in the engine (who made a succession, where its key leads); stamps, whose keys are of any type, hid a third, as a key of the old type compiles and is never read.

**Size**: the split has not made osis smaller. In osis, the libraries, the cli and the app it is a change of types, even but for the cli's errors: little there stood on an actor being a thing. What they still carry is that a thing's actor comes in a commit of its own after the thing (`make_actor`), so an account or a realm takes several. What is new in the engine is `actors.rs`: rows of records and successions, the one door by which they are learned, and what lets go of them. Waiting, serving and dedup are those of things' records (`apply::waits::Loose`, `RecordBlobs`, `State::has_record`), and nothing of commits is repeated there. What else grew is the types and encodings of actors in osis-base and osis-commit, which were a creation record's and an aspect's before.
