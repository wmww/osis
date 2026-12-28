# Ephemeral signals are a special case
> Summary: A `+~` signal is relay-only: pushed to connected peers, held by nobody, never listed. Every other use of `+` means "in memory instead of on disk". Should it mean that here too?
> Priority: normal
> Tags: tess-call, spec, engine, sync, api

Asked of Tess in issues/connection-lived-data.md.

**The change**: an ephemeral signal is held and listed in memory by the thing's setting, and reaches late joiners while a node still holds it. The whole relay-only class goes: `RelayGate`, `MAX_RELAY_BLOB`, the tables of what was delivered and seen, the relay push, a kind of clash between commits.

**The cost**: nothing is fire and forget. Under the default of no history a fire is refused, so a ring or a ping needs a short time to live set by an admin, or an ephemeral value. It is logged and fetched instead of pushed, so slower, and counts against a blind store's limit.

Middle way: a signal with no history reaches whoever listens now without being stored.
