# Core aspects understood only through the spec
> Summary: Core protocol aspects (schema/core.osis: `keys.0`, `secrets.0`, `addenda.0`, `dial.0`, `purge.0`) are the protocol's own records; their schema docs can only point to the spec. Acceptable if apps are told to leave them alone; otherwise they could move out of the user-visible aspect space.
> Priority: low
> Tags: tess-call, schema

## Recommended decision (coordinator to confirm)
Keep them where they are, documented as protocol records apps leave alone, their schema docs pointing to the spec: a second aspect space for them adds a concept to the model with no reader's gain. Remove `tess-call`.
