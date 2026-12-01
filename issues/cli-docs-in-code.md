# CLI reference lives partly in a note
> Summary: The CLI's commands are documented in `cli/src/args.rs` doc comments (`osis --help`), but value syntax, the JSON mapping and exit codes live in notes/cli.md; move them into the CLI's own help so one place states them and the note keeps only design and reasons.
> Priority: low
> Tags: cli

Write `osis help values`, `osis help json`, `osis help exit-codes` (or the clap equivalent) from notes/cli.md's sections, then drop those sections from the note and point the tests in cli/tests/it/syntax.rs at the help topics. No second copy kept in step by a test (Tess).
