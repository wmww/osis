# Engine: receiving and writing commits
> Summary: How the engine examines, pends and applies commits (`apply/`): what waits, junk, faults set aside, sessions and clocks, what a hostile peer can cost. Rules: spec/commits.md §2-§4.

**Principle**: what applies is a function of the parts held and everything else held, never of arrival order or which parts came together. Each part is judged alone. What cannot be judged yet waits in one place: the commit's pending copy (notes/pending.md).

- **No part waits for a key**: what a node opened it judges, and whether the key counts decides nothing about the write. But a part opened only by keys of a side this node is not on waits (spec/keys.md §10).
- **A part waits for a grant of its author on its thing** ordered before it (`apply::thing_wait`). One ordered after is no evidence its writer relied on; counting it judged an honest part invalid before its own earlier grant had come.
- **Content waits for its author's keys**: signed with one that the key unit held does not show, for that unit (`Reason::MissingKey`); with replaced ones alone, for a word (`Reason::Unauthored`), but where this node would speak for it itself. A role commit by a key not shown is refused, and wanted again as the keys come; by a replaced one it is taken and hidden.
- **Records** (`actors::learn`): a creation record, an actor's, a succession and what it tells prove themselves, so no commit brings them. A creation or actor record nothing here awaits stays loose (`apply::waits::Loose`), carried by its blob. A succession, or what one tells, whose judges are not held is refused with what it lacks (`Opened::Refused`), as a role commit is, and sync asks for it again as that comes (`could_feed`): one dated ahead as the clock comes to it (`waits::Ahead`), keeping its actor and date alone. A succession of a freestanding actor, or one that names another actor's, is bad input.
- **Junk**: before hashes can be checked, the first copy of each part is kept unchecked, and a copy that proves itself replaces it. So junk sent first never holds a commit back. A part that matches but is bad in itself is dropped alone: only those bytes can ever match there.
- **An applied commit all of whose held parts become unjudgeable** is forgotten as never received, and pends as if it arrived then.
- **Writing role commits**: a local commit that breaks a role rule fails before it leaves. A received one breaking only the writer's rules is applied.
- The engine's tests go through `Peer` (tests/it/common/peer.rs: `receive`, `tick`, `reexamine`), never the engine's own calls, which skip the wakes.

## Faults set aside
A local error that is not a store failure is a broken invariant of this build. The commit it arose in is left pending until the next open, reported, and the node goes on. It is never a judgement of what a peer sent. A store failure closes the node (notes/local-store.md, Failed writes). A fault in a table's act has no such unit: issues/local-engine-calls-without-set-aside.md.

## Sessions and clocks
- **Counters** live under a session drawn at each open. So a restored or cloned store writes nothing that overlaps the other copy, with no check at restore. Counters per node were rejected: two live copies would void each other. When an own write turns invalid, later writes use a fresh session.
- **Nothing a peer sends moves this node's clock.** A wrong clock harms only the node it is on. A peer's offset only feeds a notification.

## What a hostile peer can cost
- A commit on n unknown records is examined once as each arrives. A pending commit is judged again only when what it reads moves, flat in what else waits.
- What a peer makes pend is bounded per source, never by evicting another source's (issues/resource-limits.md).
- Secrets from commits not yet judged are capped per author. An insider can fill that and delay honest grants.
