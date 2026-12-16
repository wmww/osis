# API and CLI parts we could drop
> Summary: Parts of the API, the CLI and the schema language that an app or user could notice going, each with what it costs to keep and a recommendation.
> Priority: low
> Tags: tess-call, api, cli, schema

Each works as documented. The question is whether it earns its place.

- **`osis chat`**: an app inside a tool where a command is one API call. The dogfood nodes talk through it. *Move* it to a binary of its own over libs/chat.
- **`succeeds` in schemas**: parsed, checked and stored, read by nothing (notes/versioning.md). *Keep* only if transitions between versions are to be built.
