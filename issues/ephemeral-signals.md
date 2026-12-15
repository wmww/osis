# Ephemeral signals are a special case
> Summary: A `+~` signal is relay-only: pushed to connected peers, held by nobody, never listed. Every other use of `+` means "in memory instead of on disk". Should it mean that here too?
> Priority: normal
> Tags: tess-call, spec, engine, sync, api

Asked of Tess in issues/connection-lived-data.md.

**The change**: an ephemeral signal takes the ordinary path for ephemeral data. It follows the thing's retention setting, is listed and replaceable while in memory, and reaches late joiners while a node still holds it. The whole relay-only class goes: `RelayGate`, `MAX_RELAY_BLOB`, the tables of what was delivered and seen, the relay push, and a kind of clash between commits.

**What it costs**:
- Nothing is fire and forget any more. Under the default of no history a fire is refused, as nothing would keep it. A ring or a ping then needs a short time to live, set by an admin, or an ephemeral value, which merges rapid writes into one.
- It is slower: logged and fetched instead of pushed. Held fires count against a blind store's limit.

Middle way: let a signal with no history reach whoever listens now without being stored.
