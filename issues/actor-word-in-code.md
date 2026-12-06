# "actor" still names any keyed thing or a path thing inside core
> Summary: Inside core (engine, sync, their tests, the models, TLA) about 1,200 `actor`/`actors` identifiers and comments still mean the thing whose keys or secrets are meant, a unit's thing, its independent, or a thing on a commit's path. An actor is now a thing with the actor aspect (notes/terms.md, Actor): those uses read as the aspect and mislead. The other crates, the CLI, spec and notes are done, but for osis-keys' `ActorEpochs`, which engine names throughout.
> Priority: normal
> Tags: engine, naming

- Named items to rename (compiler-checked): `ActorEpochs` and `actor_epochs` (a thing's epochs), `per_unit::actors` (independents and units), `secret_actor`, `secret_actor_row`, `secret_actor_up`, `secret_actors` (a thing's independent), `held_actors*` (things whose secrets are held), `sync::held::forget_actor`, `MAX_READING_ACTORS`, `Indexes::by_actor` and `actor_run` (commits acting for a thing), `Engine::actor_role`, `as_actor`, `Carrier::Report::actor` (the unit's independent), `Mutation::actor` and `CommitPlan::actor` (the acting thing).
- Then the parameters and locals named `actor`/`actors` (most mean "the thing"): rename per function, watching for an existing `thing` binding it would shadow.
- Then comments: keep the aspect sense ("an actor", "no actor", `is_actor`, `set_actor`, `create_actor`, `mint_actors`, `NotActor`); every other use says thing, independent, holder or path.
- Test names in the path sense (`a_write_through_different_actors_is_one_split_commit_spec_wire_4` and the like) and the TLA models' `Actor` variables follow.
