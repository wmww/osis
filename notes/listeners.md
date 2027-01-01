# Listeners, commits and signal edits
> Summary: The listener model: one listener per changing read, values and signals by key type, what a listing shows, undo only from accessible history, when listeners fire, text sessions, editing a signal. Properties 1-8 are cited by tests.

## Principle
**Every read that can change has one listener, at the same address, called when that read's answer differs, whoever caused it.** A tracked read needs no address: it is followed by what it read (notes/committed-views.md, What listens).
- A **value** has a "now". Its listener is called once with the current value, then when it differs. Calls coalesce.
- A **list of commits** has none. Its listener is called once per commit whose listed form reads otherwise, and never coalesces. Subscribe first, then read a page.

**Values are written, signals are fired.** A listing and its listener share the act's word: `get`/`on_change`, `writes`/`on_write`, `fired`/`on_fire`. A scope (a thing, or some aspects) lists writes, never signals, so "edited 5 minutes ago" and undo never step through messages. Fires are listed at the signal's key.

Rejected: one `commits` listing everywhere; signals heard through a thing's `on_write`; a list of changed paths in a change event (a derived change could only say "maybe everything").

## The commit
One `Commit` type for every commit the API shows. `commit.at(t, k)` gives its part there, decoded only when asked.

**A part is listed** while it is in accessible history (spec/history.md §3; the current value's writes too, and nothing on an aspect without history), or purged where it would otherwise be listed, or is this node's own invalid write. Anything else is listed nowhere, whatever this node still happens to hold. So every synced node lists the same commits.

## Key types
`Aspect<T>` for values and `Signal<T>` for `~` keys, so mixing them does not compile. With a dynamic key a crossing write is `Invalid` at `commit()`: a write never silently does nothing. Whether history is kept is a setting of the thing, so it is not in the key.

## Undo touches only accessible history
**Undo, redo and `revert` work only on a commit the thing's setting keeps in history, and take content only from accessible history.** Otherwise they answer `NotKept`, whether or not the bytes are still here. So compaction, arrival order and timing cannot change what undo does.
- A write does not record what it overwrote, so the place it wrote must have been written in history before it, or the thing must have had history since it was made (spec/history.md §14). So set history in the commit making a thing: set later, the first write to each place cannot be undone.
- By default no history is promised, so nothing is undone. Kit and the app set a day of history on what they create.
- Undo is per author.
- Rejected: undo from whatever is held (shows housekeeping); a local undo log (answers that depend on the node).

## Text sessions
A session follows its field's value, whoever writes it.
- A value equal to its base (its own commit's echo) changes nothing, so pending typing stays pending.
- Another value commits pending typing first, then takes the merged text and reports the difference through `on_merge`.

## Signal edits
An edit is a whole fire naming the fire it replaces, counted only from the same author (spec/history.md §7). The newest version shows in the original's place.
- `replace(id, v)` refuses what the writer would not honour, so no edit ends up as a stray message. Its id is a version's: keep the original's.
- `commit(id)` reads one; `versions(id)` gives the history. Every other read is already folded.
- Purging a fire through the API takes the versions held here. One written at the same moment still shows.
- Forbidding edits (`refuse_replace`) is a writer's default, not a validity rule. Ephemeral signals cannot be edited: nobody holds the original.
- Rejected: a signal as a register (a removal would rebuild state); purge on replace for old text (it works by snapshots, and signals have none); a purge of the original ending the message for good.

## Properties
Tests cite these by step number.
1. **Ephemeral signals are commits.** Every fire reaches its aspect's commit listener once per time it reads otherwise, and value listeners hear nothing of it. A client too slow for its pushes hears its watch end (`Ended`).
2. **Undo touches only accessible history**, the same on every node, before and after a restart or a compaction.
3. **One commit model.** At every address a commit is listed exactly while it has a listed part there, and shows its listed parts there that the caller may read.
4. **Key types.** Value operations do not compile on a signal key, nor the reverse.
5. **Path listeners.** One is called exactly when the value at its path differs from that of its last call, from any cause: a write, a removal, an expiry, a purge, a flip of validity.
6. **Sessions follow every write.** An open session holds the field's value merged with its pending typing, whoever wrote the field.
7. **Callers.** Kit keeps one session per editor. An undo shows in open editors.
8. **Node state granularity**: one node-state write renders one node again.
