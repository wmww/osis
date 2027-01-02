# Replace may-grant with three-way deputize
> Summary: vision/abstract-model.md gives every grant a deputize level, `none`, `limited` or `viral`. Spec, code, API, CLI and links have one flag, may-grant, which is none or viral. So whom a link's redeemer lets in can let in others.
> Priority: normal
> Tags: perm, engine, api, spec, cli

Part of the rebuild of osis-perm (issues/design-pass.md), which also says when a deputized grant raises a role. Until then spec, code and texts keep may-grant.

- `none`: cannot grant. `limited`: may grant up to its own role, with `none` only. `viral`: with any level.
- **A grant allows giving (role, level)** iff it gives at least the role, and gives admin or: `limited` or above to grant `none`; `viral` to grant `limited` or `viral`.
- **Two ceilings per grant** in place of "lets grant" (spec/validity.md): the highest role it lets grant with `none`, and with more. A grant as restored tracks both apart: (write, limited) with (read, viral) under it is not (write, viral). Lowering `viral` to `limited` puts in question only what needed `viral`.
- A self-lower may lower the level. A deputized grant still only adds an actor with no current grant on T and carries no list.
- **Links**: L gets `limited`, so redeemers grant joiners `none` only (spec/links.md).
- **CLI**: `--deputize none|limited|viral` in place of `--may-grant`.

The flag is in: `roles.0` (schema/core.osis, spec/data-model.md, spec/wire.md, the port's codec), osis-perm (`Need`, `Lvl`), engine `flows/grants.rs`, `flows/links.rs`, `apply/validity.rs`, `Grant`, and the word "plain reader". May-grant is an old concept still built, so its word stays until this change: never call it by a new name. Then it goes in tools/old-words.toml. Change formats in place.

**In the model** (core/test/actor-model, `a_deputized_grant_has_two_ceilings`, `a_link_raises_and_goes_on_until_an_admin_ends_it`): a grant stands as an admin's, or by a grant that lets its actor give that much. Each standing grant is asked by itself, so the two ceilings, a raise and that nobody is lowered by one need no rule of their own.

An actor that is deputized and no admin speaks for its own grants once its keys have changed, as its word for its own takes no role (`a_deputized_actor_speaks_for_whom_it_let_in`). To end one that its old keys made up takes an admin, who lowers whom it let in, or puts the actor out and lets it in anew.
