# Check that a schema only changes compatibly
> Summary: `osis schema check` should compare a schema with its earlier revisions and list every break. Not for our own schemas until formats are stable.
> Priority: low
> Tags: schema, cli

`osis_schema::check(old, new)` has the rules of spec/versioning.md §4 for a pair, and only tests call it. To add: all earlier revisions, `--against-git` or `--against OLD.osis`, and a way to mark that a formerly required field is meant to get a default.
