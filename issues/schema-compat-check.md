# Check that a schema only changes compatibly
> Summary: `osis schema check` should compare a schema with its earlier revisions (git history, or a given file) and list every break. Not run on our own schemas until formats are stable.
> Priority: low
> Tags: schema, cli

`osis_schema::check(old, new)` has the rules of spec/versioning.md §4 for a pair, and only tests call it. To add: a function over all earlier revisions, and `--against-git` or `--against OLD.osis` on the command.

Rules: nothing dropped but by `reserved`, no number reused, an existing number keeps a compatible type, an aspect's markers change only with a new version, versions ascend. Giving a formerly required field a default needs a way to mark that it is meant.
