# "actor" still names any keyed thing or a path thing in parts of core
> Summary: Engine's rotation and key code, osis-keys (`ActorEpochs`) and a few sync files still use `actor`/`actors` for the thing whose keys or secrets are meant, a holder, or a thing on a commit's path. An actor is a thing with the actor aspect (notes/terms.md, Actor): those uses read as the aspect and mislead. The rest of core, the models and TLA are done.
> Priority: normal
> Tags: engine, naming

What is done uses: `thing` for the thing whose keys, secrets, epochs or units are meant; `holder` for one holding a role; `acts_for` for the thing a commit acts for (`Mutation::acts_for`, `CommitPlan::acts_for`); "independent" for the thing a derived secret comes from; "purge author" or "sender" where that is meant. The aspect sense stays ("an actor", "no actor", `is_actor`, `set_actor`, `create_actor`, `mint_actors`, `NotActor`, `Mutation::actors`, `Indexes::actors`, `actor_of` and `make_actor` test helpers that mint actors).

Left, file by file (whole-word `actor`/`actors` counts; most are the old sense):
- osis-keys: `ActorEpochs` (174 uses across keys and engine): a thing's epochs.
- core/engine/src/rotation/ (376), apply/keys.rs (94), engine/secrets.rs (73), engine/mod.rs (65), per_unit/blobs.rs (42), sync/set.rs (13), sync/bodies.rs (3), per_unit/mod.rs (1).
- core/sync/tests/it/opens.rs (12, and the test `strangers_proving_actors_keep_a_record`), core/sync/src/opens (1).
- core/test/tla/rotation/README.md (35), core/test/tla/run.sh (1).
- Two unclear comments: retention/needed.rs:4 ("all of a key" followed by the old word), tests/it/evidence/walk.rs:316 ("sid D's actor reused").

Named items left (each touches a file above):
- `per_unit::actors` (module; units and independents) and its users in engine/mod.rs, sync/set.rs, sync/units.rs, flows/mod.rs, rotation tests.
- `held_actors`, `held_actors_feed`, `held_actors_has` (rotation/mod.rs; users sync's life.rs, local_peer.rs, tests): things whose secrets are held.
- `sync::held::forget_actor` (users per_unit/blobs.rs, rotation/lost.rs), `Leaving::actors` (rotation/lost.rs; users sync/held.rs, tests/it/facade.rs).
- `MAX_READING_ACTORS` (secrets.rs, keys.rs), `Indexes::by_actor` and `actor_run` (engine/mod.rs; commits acting for a thing).
- `Engine::actor_role` (engine/acting.rs; users osis's read.rs, rotation/tests_reseal.rs): the role of a thing the node acts as.
- `sealable_actor` (rotation tests, per_unit/certs.rs): read before renaming.

Once none is left, `tools/policy.py` `dead_words` may refuse the old sense where a pattern can tell it apart.
