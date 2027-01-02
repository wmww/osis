# Schemas: what tools and developers lack
> Summary: Nothing checks that a schema only changes compatibly, and a tool that meets an app's key cannot find the schema it is from.
> Priority: low
> Tags: schema, cli, api

- **Compatibility check**, wanted before the first release: `osis_schema::check(old, new)` has the rules of spec/versioning.md §4 for a pair, and only tests call it. To add: an `osis schema check` against all earlier revisions, and a way to mark that a formerly required field is meant to get a default.
- **Finding a schema**: an app's keys start with a tid its developer administers (spec/data-model.md §2). Direction: that thing, readable by the public, says in one core aspect where each `.osis` file is. Rejected: a URL in `body.0` (untyped); a schema hash on the wire (Tess); a registry (a coordinator).
