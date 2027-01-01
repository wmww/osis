# Notifications
> Summary: Core's one channel for errors, warnings and events a user may want to know: signals the node fires on its own node root. The kinds, how floods are bounded, when they are written, who reads them.

**Principle**: a notification is a fire of `notification~0` on the node root, by the node. Nothing holds a role there, so it never leaves the node. An app listens and reads history as for any signal, kept 30 days by default. Nothing correct depends on anyone reading one.

It has a kind, a message for a person, details for a developer, and a count with first and last times (schema/core.osis). It names things and commits by weaks and IDs, never by strongs, and never copies content.

## Kinds
A new kind is a new case in core's schema, noted with `Engine::notify`.
- `fork`: found on a thing the node reads, or of an actor's keys.
- `stranded`: the node can read nothing new of a thing until a node that has the keys seals them to it.
- `lost_access`: read access ended by another's act. None for the node's own leave.
- `refused`: data from another node refused. `own_write_invalid`: parts of an own commit judged invalid.
- About the store: `store_readable` (files readable by others), `fault` (a commit set aside for a fault), `unclosed` (the last session did not close).
- `uncommitted` (a background write that could not be made), `not_held`, `mismatch`, `unreadable`, `parked`, `clock_skew`, `callback` (an app's callback panicked).

What nobody acts on (a connection up or down, a commit waiting) goes to `tracing`. Not built: telling that an address never answers, or that sync has stopped.

## Coalescing and the bound
A hostile peer can provoke reports without end, and each is a commit (`events::notices`). One report is open per kind and subject. Later occurrences raise its count, written at intervals that double up to an hour. An hour of quiet closes it. At most 8 subjects per kind are open; the rest go to one overflow report. So commits per kind are bounded by a rate, whatever a flood's volume.

## Writing
Noting writes nothing. The handle writes what is due after each call's own work, never in the transaction that failed. A failure to write one drops it, so a failing store cannot loop.

### Failed store
The call answers `Storage` or `OutcomeUnknown` and the node closes; nothing more is written. A record written at open and removed by a clean close tells the next open that the last session ended badly.

## Who reads them
The node alone, and a client acting as the node. A phone showing its server's warnings would need a role on the node root, which is not allowed. Open for Tess: let it be granted, or have an app copy what it wants into an account's thing.
