# Fork state as an aspect of the node thing
> Summary: A fork is read through `forks()`, a `fork` notification and `Error::Pending`; notifications showed node-only state can live on the node thing N with no API of its own. Whether fork state (which forks are open, the side taken, chosen or not) should be a value aspect on N, read and heard with `at`/`on_change` and maybe chosen by writing it, removing `forks()`, `Fork` and perhaps `choose_side`.
> Priority: low
> Tags: tess-call, osis

- Today: `forks() -> (Vec<Fork>, usize)` lists open forks with their side, `choose_side(ForkId, ForkSide)` takes one, and a `fork` notification (a fire on N) tells when one is found. The notification cannot stand in for the listing: it expires by N's history setting and coalesces, and vision/forks.md wants the side switchable while the fork is open.
- Option: the node writes a value aspect on N (a map from a fork's id to target, author, holder, commit, side, chosen), as it writes notifications. An app reads it with `at(node(), FORKS)` and hears it with `on_change`: no listing call, no `Fork`/`ForkId` types beyond the schema's. Choosing a side could be a write of the `side` field the engine reads, removing `choose_side` too.
- What it costs or needs deciding:
  - Every side taken or switched becomes a commit on N (rare: forks are rare). The flood bound `forks()` has (`LIST_MAX`: a removed admin can sign any number of removals) would become a bound on the aspect's entries.
  - Choosing by a data write makes the engine's validity walk read an aspect of N. N is this node's alone (no thing holds a role on it), so the choice stays per node as vision/forks.md says, but it is a new kind of input to the walk.
  - Sync status (`status()`, `on_status_change`) is the same shape of node-only state, but it changes on every sync step: as commits it would be N's busiest writes, the reason connection events are kept out of notifications (notes/notifications.md). So status would stay a call, and forks would read differently from status.
