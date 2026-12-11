# Notifications
> Summary: Design, not built. Core's one channel for errors, warnings and events a user may want to know: ordinary signal fires the node makes on its own node thing, so listening, persistence, typing and versioning are the existing signal API, history setting and schema. The aspect, kinds, the rate bound, writing rules, what it deletes, open questions.

To build: issues/notifications-unbuilt.md.

## Principle
**A notification is a fire of `notification~0` on the node thing N, by the node.** Only the node reads N (spec/sync-set.md §1: no thing holds a role on N), so nothing leaves the node, and the node can always write N. Everything else follows from N being an ordinary thing: an app listens with `on_fire`, catches up with `fired`, keeps as long as N's `retention^.0` says, and reads it through the generated key. No call, type or wire row exists for notifications alone.

## The aspect
`signal notification~0: notification;` in schema/core.osis, beside N's other aspects (spec/data-model.md §9 table).
```
type notification = struct {
    kind 0: notification_kind,  // what happened, with its structured details
    message 1: string,          // for a person: what happened and what they can do
    details 2: string,          // for a developer or agent: the technical account
    count 3: u64,               // occurrences this report covers (Coalescing)
    first 4: timestamp,
    last 5: timestamp,
};
```
- `notification_kind` is an enum with one case per kind, each carrying a struct of its own fields (Kinds). Things, actors and peers are named by **weak** references: a strong in N would make the node hold what it names.
- **No content is copied in**: a notification names tids, commit IDs and roles, never a value, name or body of another thing. Otherwise N would keep a thing's content past lost access, purge or release.
- `message` and `details` are written by core from its own facts. Structured fields use API words only (no unit, epoch, rotation); `details` may say anything that helps a fix.

## Persistence
- History is N's `retention^.0` entry for `notification~0`, as for any signal (spec/history.md §7). The node writes that entry at its first start: `keep` for D after the fire (a picked value, notes/arbitrary-values.md; the order of a month: long enough for someone to read what happened while the app was not running). An app may change it like any setting.
- A writer writes no fire its setting would not keep (spec/history.md §7), so a setting keeping none turns notifications off. That is the setting's own property, not a special case.

## Listening
`db.at(db.node(), core::NOTIFICATION).on_fire(f)` from now on, `.fired(q)` for what is kept. A coalesced report is one fire whose later counts are edits (`replace`), so `on_fire` tells the same ID again with its newest version and a UI updates one row. A thin client acting as the node reads N as the node does; a client with a thing of its own reads nothing of N (question 3).

## Kinds
A new kind is a new enum case in core's schema. An app built with the same core reads every case; one of another build (a thin client) reads an unknown case's `kind` as absent (spec/versioning.md §5), so apps read `message`, `details`, `count` by path, and an unknown kind still shows as text. No `Other` case and no version field.

First kinds (fields beyond the common ones):
- `fork { fork, target, author, holder, side: option<side>, chosen }`: a fork found, with the side taken by default, or none (pending once vision's pending state is built: today the node reads by the walk). Replaces `on_fork`. `forks()` and `choose_side` stay: a listing of state and an act, which a bounded, expiring log cannot stand in for.
- `stranded { thing, writer: option<actor> }`: this node can read nothing new of `thing` until a holder gives it the keys; `writer` is the author of the change of keys that left it out, where one did (issues/writer-rotation-picks-readers.md: what lets an admin see the harm and remove the writer). `status()` keeps the state; this is the event.
- `refused { reason, author: option<actor>, peer: option<node>, things, commit: option }`: data from another node refused. `reason`: malformed, double signed (one session's counters reused), colliding record. `author` only where a signature verifies it.
- `flood { limit, author: option<actor>, peer: option<node>, things }`: a resource limit reached by what another node sends (issues/resource-limits.md; today's `EphemeralRefused` is one).
- `store { reason }`: the local store. Readable by others, a commit set aside for a fault of this build or of damaged storage (today `Fault`), and the last session ended without closing (Failed store, below).
- `lost_access { thing, by: option<actor> }`: replaces `LostAccess`, and names who removed the node (issues/api-deferred.md).
- The rest of today's diagnostics, each a kind: `own_write_invalid`, `uncommitted` (a background write waiting), `not_held`, `mismatch`, `unreadable`, `parked` (a newer format), `clock_skew`, `sync_stopped`, `unreachable` (dials to an address keep failing), `callback` (an app callback panicked).

Not notifications: what nobody acts on (a commit waiting for what it depends on, a connection up or down) goes to `tracing`, the standard Rust log facade (core/base already depends on it), never into a commit.

## Coalescing and the bound
A hostile peer can provoke reports without end; each report is a commit. Bound:
- A report's **subject**: for a peer-caused kind, the verified author where that author holds a role on a thing the node holds (rosters are admins' to bound), else the peer node; for a local kind, the thing or AK it is about. One open report per (kind, subject).
- A report is fired at its first occurrence. Later ones only raise its count and `last` in memory, written as an edit at intervals doubling while it continues; a quiet interval closes it, and the next occurrence opens a new report.
- At most B subjects per kind have open reports; past that, occurrences go to one overflow report per kind ("and n more from m sources").
- So notification commits per kind are bounded by a rate independent of the flood's volume, and N's storage by that rate times D. Counts are exact within a report; only naming is given up past B. The base interval, quiet interval and B are picked values (notes/arbitrary-values.md). The in-memory state is at most B + 1 reports per kind; an open starts it empty.

## Writing
- The engine notes a notification in memory where it finds one (a read's mismatch, a sync step's refusal, a failed own write) and writes it in its next transaction of its own, after the work that found it: never inside a read, never in the transaction that failed. A fire on N is a commit of its own (spec/sync-set.md §1), its own storage transaction's part.
- A failure writing a notification is a failed durable write like any (notes/local-store.md, Failed writes: the node closes); it is never itself reported, so a failing store cannot loop.
- **Failed store**: the call whose commit failed returns `Storage` or `OutcomeUnknown` and the node closes; nothing is written. The next open fires `store` "the last session ended without closing" with what the open finds durable: a session record left open (written at open, cleared by a clean close: one write each), the root or the database repaired, commits set aside as faults. The original error is only what the failing call returned; a crash and a power cut read the same.

## Inventory: what core reports today, and its fate
| Today | Fate |
|---|---|
| `Osis::on_diagnostic`, `Diagnostic` (16 variants), engine `DiagnosticKind` (20) and `Event::Diagnostic`, the dedup and per-peer window (`PER_PEER`, `WINDOW_MS`, `DEDUP`) | Deleted: kinds above; `Handled` material to `tracing`; the window replaced by Coalescing |
| `Osis::on_fork`, engine `Event::ForkDetected` | Deleted: `fork` kind. `forks()`, `choose_side`, `ForkId` stay |
| Client port filters `[4]` (diagnostics) and `[8]` (forks), spec/wire.md | Deleted: the address filter `[6]` (commits at an address) carries fires on N |
| `Error::Stranded`, `Storage`, `OutcomeUnknown`, `Closed` | Stay: a call's own result. A failed store adds the next open's `store` report |
| `status()`, `on_status_change`, `SyncState::Stranded`, `UnitSync::not_taking` (full or refusing peers) | Stay: state, not events; the `stranded` kind is the event |
| `retained_copies` | Stays: state |
| CLI `diag [--follow]`, `-v`; kit's `Msg::Diagnostic` | Rewritten over `fired`/`on_fire` on N; `diag` stops on `sync_stopped` as now |

## What else changes
- spec/data-model.md §9 table: a `notification~0` row (on N, fired by the node alone). spec/sync-set.md §1: N's first-start history entry. "Reported as a diagnostic" becomes "reported as a notification" in spec/versioning.md §5, spec/sync-set.md §2 Not held, spec/data-model.md §1 and §6, spec/sync-streams.md §1.
- notes/api.md (Diagnostics, Watching, Errors), notes/api-design.md (Standing rules: "peer-caused problems are diagnostics" and the `Mismatch` line), notes/listener-design.md (the diagnostics row), notes/cli.md, the `Error` docs, notes/arbitrary-values-table.md (the events row goes, the new values come), a row in notes/growth.md for N's notifications (bounded by the rate times D).

## Checked against
- notes/api-design.md: one way (the `on_diagnostic` and `on_fork` channels go in the same change); no new word but "notification"; no leak in structured fields; nothing correct depends on anyone reading one (standing rule kept); a closed node's failure stays visible as the call's error.
- vision/forks.md, User interaction: "a way to receive fork notifications (possibly with the same mechanism as other errors/alerts), and a way to select a side": the `fork` kind and `choose_side`. Automatic side selection: the fork notification carries the default side; an app may leave it unshown.

## Open questions
1. A notification must not copy content (The aspect). Is a tid of a thing the node lost access to, kept for D, acceptable, or must lost access and release edit out notifications naming it?
2. Notifications another device of the same person sees (a phone showing its server's warnings) need a role on N, which N's rule forbids. Keep N unreadable by others, with an app copying what it wants into an account thing, or let N be granted?
3. A client with a thing of its own sees no notifications: should the node fire those about the client's own writes (its `uncommitted`, `own_write_invalid`) on the client thing instead?
4. Connection chatter to `tracing` makes a second channel for log material. Tess's direction is one channel; the cost of one commit per connection event says otherwise.
