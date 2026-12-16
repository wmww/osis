# API and CLI parts we could drop
> Summary: Parts of the API, the CLI and the schema language that an app or user could notice going, each with what it costs to keep and a recommendation.
> Priority: low
> Tags: tess-call, api, cli, schema

Each works as documented. The question is whether it earns its place.

- **A thin client of several nodes** (`Osis::connect` takes a list). Every thing is asked after at each node in turn, statuses are merged, and calls about the node itself are `Unsupported`. No app or command passes more than one. *Drop*: one client, one node; an app that wants two makes two clients.
- **A node as another node's client** (`connect_node`, `set_source`, `sources`, CLI `--connect` and `source`). A node reads chosen things at another node instead of syncing them. It puts a source check in front of every call, a rule for things held both ways and a hand-off in each direction. *Drop*, unless reading without storing is wanted from a program that also has a store: a thin client beside the node does that today.
- **`aspects.0`**: an aspect no one writes that reads as the list `aspects(t)` gives. *Drop*: one way to ask.
- **`AspectRef::writes` and `on_write`**: the same listing as `Osis::writes` and `on_write` with a scope of one aspect. *Drop*, or keep as the partners of `fired` and `on_fire`.
- **`CommitPage::complete`** is always `true` until sync says when commits may still arrive (issues/sync-unbuilt.md). *Drop until then*: it answers what it does not know.
- **`osis chat`**: an app inside a tool where a command is one API call. The dogfood nodes talk through it. *Move* it to a binary of its own over libs/chat.
- **`succeeds` in schemas**: parsed, checked and stored, read by nothing (notes/versioning.md). *Keep* only if transitions between versions are to be built.
