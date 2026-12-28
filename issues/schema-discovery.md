# No convention for finding an app's schema
> Summary: Nothing on the wire names a schema, so a tool meeting an unknown app key sees numbered fields. Direction: the thing whose tid starts the key says where its schemas are.
> Priority: low
> Tags: schema, api, spec

An app's keys start with a tid its developer administers (spec/data-model.md §2). Let that be a thing the public may read, with one core aspect, `schema.0: map<string, string>`, from an aspect name to the URL of its `.osis` file, `""` for all others. A tool reads it, fetches the file and registers it.

Rejected: a URL in `body.0` (untyped); a schema hash on the wire (Tess); a registry (a coordinator).
