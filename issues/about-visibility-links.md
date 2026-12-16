# The About facet lists a link's thing as a person
> Summary: `compute_visibility` (behind the `visibility` memo) in libs/kit/src/facets/about.rs walks `grants` and names every actor but tags, so a link's K (a contact link's included: one per contact on a profile) shows as "someone"; it should use the `kind` `Osis::actors` gives (`ActorKind`) and read a link's joiners through K.
> Priority: normal
> Tags: kit, app

The kind is on `Osis::actors`, not `grants`: the fix is a reshape of the walk around it, not a one-liner, and the app rule (notes/app.md) is checked there.
