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

roles-model first: `viral` lowered to `limited`, and a restored grant of two levels.
