# Engine: receiving and writing commits
> Summary: How the engine examines, pends and applies commits (`apply/`): what waits and why, evidence, junk, faults set aside, sessions and clocks, what a hostile peer can cost. Rules: spec/commits.md §2-§4.

**Principle**: what applies is a function of the parts held and everything else held, never of arrival order or which parts came together. A bad header or signature refuses the commit. Each part is judged alone. What cannot be judged yet waits in one place: the commit's pending copy (notes/pending.md).

## What lets a part in
Each check is judged again whenever its input moves (spec/commits.md §4), and no part counts toward letting itself in.
- **Records and grants on its path** must be held: an unknown one is waited for.
- **Its thing** must be in the node closure.
- **Its epoch** must be taken in for writes: a held, valid rotation commit made it. A part that had joined waits again if its epoch stops being so.
- **Validity** never waits for an epoch: an invalid part drops whatever its epoch.
- What an epoch's wait reads is never itself held back by an epoch. So the order is records and role parts, then epochs, then content.

## Evidence missing
A part waits for the grants of the one path it states, as the walk reads them. A grant ordered after the part is no evidence its writer relied on. Counting it judged an honest part invalid before its own earlier grant had come.

## Junk and bad parts
- A part that does not match its header's hash, or is of the wrong storage class, is dropped alone.
- Before hashes can be checked, the first copy of each part is kept unchecked, and a copy that proves itself replaces it. So junk sent first never holds a commit back.
- A part that matches but is bad in itself is dropped alone: only those bytes can ever match there.
- `created.0` must be exactly one minting, so no junk enters a state kept for good.

## Faults set aside
A local error that is not a store failure is a broken invariant of this build. The commit it arose in is left pending until the next open, reported, and the node goes on. It is never a judgement of what a peer sent. A store failure closes the node (notes/local-store.md, Failed writes). A fault in a table's act has no such unit: issues/local-engine-calls-without-set-aside.md.

## Unjudgeable commits and parts
- An applied commit all of whose held parts become unjudgeable is forgotten as never received, and pends as if it arrived then.
- A pending commit stays only while something carries it: an entry in the sync store, or a report.
- Test peers go through `local_peer::Peer` (`receive`, `tick`, `reexamine`), never the engine's own calls, which skip the wakes.

## Sessions and clocks
- **Counters** live under a session drawn at each open. So a restored or cloned store writes nothing that overlaps the other copy, with no check at restore. Counters per node were rejected: two live copies would void each other.
- When an own write turns invalid, later writes use a fresh session.
- **Nothing a peer sends moves this node's clock.** A wrong clock harms only its holder. A peer's offset only feeds a notification.

## Writing role commits
A local commit that breaks a role rule, or has any delta invalid here, fails before it leaves. A received one breaking only the writer's rules is applied, and each grant write is judged on its own.

## What a hostile peer can cost
- A commit on n unknown records is examined once as each arrives.
- A pending commit is judged again only when what it reads moves, flat in what else waits.
- What a peer makes pend is bounded per source, never by evicting another source's (issues/resource-limits.md).
- Secrets from commits not yet judged are capped per author. An insider can fill that and delay honest grants.
