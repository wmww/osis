# No convention for finding an app's schema
> Summary: Nothing on the wire names a schema, so a tool meeting an unknown app key sees numbered fields. Proposed: the thing whose tid starts the key carries a map from aspect name to the schema's URL.
> Priority: low
> Tags: schema, api, spec

An app's keys start with a tid its developer administers (spec/data-model.md §2). Core distributes no schemas (spec/versioning.md).

**Adopt**: that tid is a thing of its own, one per app, which the developer lets the public read. It carries one core aspect, `schema.0: map<string, string>`, from an aspect name to the URL of its `.osis` file, with `""` for all others. A tool reads it, fetches the file and registers it. Versions are resolved inside the file. A developer who publishes nothing keeps numbered fields for strangers, as today.

Rejected: a URL in `body.0` (untyped); a schema hash on the wire (Tess); a registry (a coordinator).
