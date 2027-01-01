# Schemas: what tools and developers lack
> Summary: Nothing checks that a schema only changes compatibly, a tool meeting an unknown app key cannot find its schema, and a proposal for templates waits on Tess.
> Priority: low
> Tags: schema, cli, api, tess-call

- **Compatibility check**, wanted before the first release: `osis_schema::check(old, new)` has the rules of spec/versioning.md §4 for a pair, and only tests call it. To add: an `osis schema check` against all earlier revisions, and a way to mark that a formerly required field is meant to get a default.
- **Finding a schema**: an app's keys start with a tid its developer administers (spec/data-model.md §2). Direction: that thing, readable by the public, says in one core aspect where each `.osis` file is. Rejected: a URL in `body.0` (untyped); a schema hash on the wire (Tess); a registry (a coordinator).
- **Templates. For Tess**: should a schema be able to name bundles of starting writes, which creating a thing from one makes in its first commit, recorded nowhere? Or stay with one way to create a thing, by plain writes?
