# Notifications
> Summary: Core's one channel for errors, warnings and events a user may want to know: fires of `notification~0` the node makes on its own node thing, so listening, persistence, typing and versioning are the existing signal API, history setting and schema. The aspect, kinds, the rate bound, writing, failed stores, what is not built.

## Principle
**A notification is a fire of `notification~0` on the node thing N, by the node.** Only the node reads N (spec/sync-set.md §1: no thing holds a role on N), so nothing leaves the node, and the node can always write N. Everything else follows from N being an ordinary thing: an app listens with `on_fire`, catches up with `fired`, keeps as long as N's `retention^.0` says, and reads it through `core::NOTIFICATION`. No call, type or wire row exists for notifications alone; a main session of the client port hears them through the commit listener filter (`[6]`, spec/wire.md) like any fire. Nothing correct depends on anyone reading one.

## The aspect
`signal notification~0: notification;` in schema/core.osis (the one signal among core aspects, spec/data-model.md §9), Rust types in osis-schema `core_types` (`Notification`, `NotificationKind`).
- `notification { kind, message, details, count, first, last }`: `kind` an enum with one case per kind carrying its own struct; `message` for a person (what happened, what they can do), `details` for a developer; `count` the occurrences the report covers, from `first` to `last`.
- Things, actors and commits are named by **weaks** and IDs: a strong in N would make the node hold what it names.
- **No content is copied in**: a notification names tids, commit IDs and roles, never a value, name or body of another thing. A notification may keep the tid of a thing the node later lost access to or released, for as long as N's setting keeps it.
- A kind this build does not know reads as `kind: None` (`Notification`'s codec reads the field leniently, spec/versioning.md §5: that path reads as absent), so `message`, `details` and `count` still show. This matters for a thin client of a node of another build; a node itself never stores one, as a core aspect holds only what its build's core type takes (osis-commit `check_types`). No `Other` case, no version field.

## Kinds
A new kind is a new enum case in core's schema, noted where the engine, sync or the API layer finds it (`Engine::notify` with an `osis_engine::Note`; its constructors hold the messages).
- `fork { target, author, holder, commit, op, side }`: a fork found over a thing the node reads, with the side taken by default, or none: the thing is pending (spec/validity.md §5.2 Pending). `forks()` and `choose_side` stay: a listing of state and an act, which a bounded, expiring log cannot stand in for.
- `stranded { thing, by }`: this node can read nothing new of `thing` until a holder gives it the keys; `by` whose writes stranded it, each with what it did (spec/sync-status.md §3, Who stranded; osis-sync's status, once the stranding is settled: spec/sync-status.md §4 Settled). `status()` keeps the state; this is the event.
- `refused { reason, author, things, commit }`: data from another node refused; `reason` malformed, double signed (one session's counters used twice), colliding record.
- `store { reason, things, commit }`: the local store: readable by others, a commit set aside for a fault of this build or of damaged storage (Failed store for the third), the last session ended without closing.
- `own_write_invalid { commit, things }`: parts of an own commit judged invalid, `things` theirs; a part on a thing no longer held here (released, a link's seed thing finalized, its record gone) is judged against nothing and tells nothing.
- `lost_access { thing }`: read access lost to another's act; none where the node lost it by its own leaves alone: every path it read the thing through ended by an own self-removal, whichever own node made it (`departures::left_itself`).
- `uncommitted { things }` (a background write waiting: a text session's edits, an addendum, a cover or snapshot the engine could not write), `not_held { thing, target }`, `mismatch { thing }`, `unreadable { thing }`, `parked { things, commit, author }`, `clock_skew`, `callback` (an app callback panicked).

Not notifications: what nobody acts on (a commit waiting for what it depends on, a connection up or down, a dial failing) goes to `tracing`, the standard Rust log facade, never into a commit: as commits, connection events would be N's busiest writes.

Not built: `flood` (a payer past the node's fair level, notes/resource-limits-design.md), `unreachable` (dials to an address keep failing), `sync_stopped` (no code reports the driver's death today: waits fail `Network`), `lost_access`'s remover (issues/api-deferred.md).

## Coalescing and the bound
A hostile peer can provoke reports without end; each report is a commit. `osis_engine::events::notices`:
- A report's **subject**: the thing it is about, or for a refusal or a parked commit the author the commit names (else its first thing); none for a kind about the node. One open report per (kind, subject).
- The first occurrence is a fire. Later ones raise its count in memory, written as an edit (`replaces`) once its interval passed: `FIRST_EDIT_MS`, doubling up to `QUIET_MS`. `QUIET_MS` without an occurrence closes it; the next occurrence opens a new one.
- At most `SUBJECTS` subjects per kind have open reports; past that, occurrences go to one overflow report per kind ("and more like it, from other sources").
- So notification commits per kind are bounded by a rate independent of a flood's volume or number of sources, and N's storage by that rate times the keep bound (notes/growth.md). Counts are exact; only naming is given up past `SUBJECTS`. Memory: at most `SUBJECTS` + 1 reports per kind; an open starts empty. The subject only decides naming: the bound holds whoever chooses it, so an unverified author is fine there.

## Writing
- Noting never writes: the engine notes in memory where it finds one (a read's mismatch, a step's refusal, a failed own write). What a transaction or step notes goes with it if it fails (`Events::truncate`), as its queued events do, so a report tells only what stood; a failure reported after its step rolled back is noted after it. The `osis` handle writes what is due after each call's own work (`ReadOnly::locked`, `Engine::write_notifications`), each fire a commit of its own on N; never inside a read, never in the transaction that failed. An edit due later arms a timer (`Inner::after`); without a runtime the next call writes it. A clean close writes every count not yet written.
- The node writes N's `retention^.0` entry for `notification~0` at its first start: keep for 30 days after the fire (`NOTIFICATION_KEEP_MS`, notes/arbitrary-values-table.md). An app may change it like any setting; a setting keeping none turns notifications off, as a writer writes no fire its setting would not keep (spec/history.md §7): the write fails and the report is dropped.
- A failure writing a notification drops it and is never itself reported, so a failing store cannot loop (a failed durable write closes the node anyway, notes/local-store.md Failed writes). A panicking `on_fire` listener of notifications is told of itself again at each edit, which the bound above limits.
- **Failed store**: the call whose commit failed returns `Storage` or `OutcomeUnknown` and the node closes; nothing is written. The `session` app record, written at open and removed by a clean close (one write each), tells the next open that the last session ended without closing: a `store` report. A crash and a power cut read the same.

## Who reads them
N's alone: the node, and a thin client acting as the node (a main session). A client with a thing of its own reads nothing of N, including reports about its own writes (they are the node's). Notifications another device of the same person sees (a phone showing its server's warnings) would need a role on N, which N's rule forbids; open for Tess: keep N unreadable, with an app copying what it wants into an account thing, or let N be granted.
