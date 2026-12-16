# The About facet lists a link key as a person
> Summary: `compute_visibility` (behind the `visibility` memo) in libs/kit/src/facets/about.rs walks `grants` and names every non-tag holder, so a link's K (a contact link's included: one per contact on a profile) shows as "someone"; it should use `holders`' `kind` (`HolderKind`: Thing, Link, Key, Public) and read a link's joiners through K.
> Priority: normal
> Tags: kit, app

`Holder::kind` is on `holders`, not `grants`: the fix is a reshape of the walk around `holders`, not a one-liner, and the app rule (notes/app.md) is checked there.
