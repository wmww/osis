# Stub statements show every peer the node's closure
> Summary: A node names the thing unit of each of its stubs in every open, whatever the open covers (spec/sync-opens.md §4 Finding units), and the peer keeps those statements, so a peer sharing one public channel learns the addresses of the node's teams, its contacts' accounts and each private doc it holds a link to; answering a stub statement with the reader class also tells the stub side this node reads it.
> Priority: normal
> Tags: security, sync, spec

A face of issues/keeper-learns-past-promise.md.

Cause checked by reading the spec, not run.

The peer keeps stub statements in the record even for units it does not sync (§3 The peer's statements). Stubs are every strong target the node cannot read, every record chain up to its first sharing point, and every holder at sync or above on the roster of anything it holds (spec/sync-set.md §2 Stubs). Any peer that knows a tid confirms it from the address (issues/addresses-guessable.md). Separately, answering a stub statement with the reader class tells the stub side that this node reads X (its membership of a team, say), which no proof on the connection showed. §4's "a peer learns of such a unit only what an open at its level shows" holds only for read and kept units; breaks spec/sync.md §2 (no thing's structure to keepers).

Direction: name a stub's thing unit only within opens that the naming side judges cover it in the stub class (it can: it follows X because X holds a role on something it holds). The answerer gives the stub class whatever its own class is. Or state the property weaker.
