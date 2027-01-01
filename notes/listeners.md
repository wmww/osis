# Watching, commits and signal edits
> Summary: What a watch and a hearing are told and why there is nothing else to listen with; what history shows; reverting only from accessible history; text sessions; editing a signal. Properties 1-8 are cited by tests.

## Principle
**What is read through a watch is what it listens to**, whatever moves it: a write, an expiry, a role, a connection (notes/committed-views.md, What listens).
- Everything with a "now" is read, so it is watched: a value, a position in one, a page of a history, how a thing syncs. A call says that something reads otherwise, never what: the watch reads again.
- **A fire is an event.** An ephemeral one is held by nobody and no read shows it, so fires are heard one by one by `on_fire`, which never coalesces. Begin to listen, then read a page.

**Values are written, signals are fired.** The history of a thing is of its values alone, so "edited 5 minutes ago" and undo never step through messages. Fires are in the history of the signal's aspect.

Rejected: a listener per kind of read (each needs its own first call, equality and way through a client); telling the source of a change or a list of changed paths (a derived change could only say "maybe everything"); waits beside watches.

## The commit
One `Commit` type for every commit the API shows, in `Reads::history` or by `on_fire`. `commit.at(t, k)` gives its part there, decoded only when asked.

**A part is shown** while it is in accessible history (spec/history.md §3; the current value's writes too, and nothing on an aspect without history), or purged where it would otherwise be shown. Anything else is shown nowhere, whatever this node still happens to hold, a write of its own that counts no more included: a notification told of that. So every synced node shows the same commits.

**A role commit** is told by its parts, all on `core::GRANTS`. A commit that reverts another names it, and `in_effect` says that no revert in effect reverts it.

## Key types
`Aspect<T>` for values and `Signal<T>` for `~` keys, so mixing them does not compile. With a dynamic key a crossing write is `Invalid` at `commit()`: a write never silently does nothing. Whether history is kept is a setting of the thing, so it is not in the key.

## Undo touches only accessible history
**A revert works only on a commit the thing's setting keeps in history, and takes content only from accessible history.** Otherwise it is `NotUndoable`, whether or not the bytes are still here. So compaction, arrival order and timing cannot change what it does. Which commit Undo takes back: notes/undo.md.
- A write does not record what it overwrote, so the place it wrote must have been written in history before it, or the thing must have had history since it was made (spec/history.md §14). So set history in the commit making a thing: set later, the first write to each place cannot be undone.
- By default no history is promised, so nothing is undone. Kit and the app set a day of history on what they create.
- Rejected: reverting from whatever is held (shows housekeeping).

## Text sessions
A library of the kit's (`libs/kit/src/text_session.rs`), over reads, `edit` and a watch. A session follows its field's value, whoever writes it.
- A value equal to its base (its own commit's echo) changes nothing, so pending typing stays pending.
- Another value commits pending typing first, then takes the merged text and tells the edits that lead there.
- `edit(base, new)` is carried through the changes made between `base` and the buffer, so a merge landing between the UI's read and the keystroke cannot move it.
- Two locks: a short one for the buffer, taken by keystrokes, and one held across a save or a merge. So typing never waits for a save, and typing during one stays pending.

## Signal edits
An edit is a whole fire naming the fire it replaces, counted only from the same author (spec/history.md §7). The newest version shows in the original's place.
- `replace(id, v)` refuses what the writer would not honour, so no edit ends up as a stray message. Its id is a version's: keep the original's.
- `Scope::Commit` has the fire and each edit, as written: the newest there is how it reads now. Every other read is already folded.
- Purging a fire through the API takes the versions held here. One written at the same moment still shows.
- Forbidding edits (`refuse_replace`) is a writer's default, not a validity rule. Ephemeral signals cannot be edited: nobody holds the original.
- Rejected: a signal as a register (a removal would rebuild state); purge on replace for old text (it works by snapshots, and signals have none); a purge of the original ending the message for good.

## Properties
Tests cite these by step number.
1. **Ephemeral signals are commits.** Every fire reaches `on_fire` once per time it reads otherwise, and no watch hears of it. A client too slow for its pushes, or that lost its node, is told that it may have missed some.
2. **A revert touches only accessible history**, the same on every node, before and after a restart or a compaction.
3. **One commit model.** A commit is in the history of a scope exactly while it has a part there to show, and shows its parts there that the caller may read.
4. **Key types.** Value operations do not compile on a signal key, nor the reverse.
5. **Positions.** A watch that read a position in a value is called exactly when the value there differs from what it read, from any cause: a write, a removal, an expiry, a purge, a flip of validity.
6. **Sessions follow every write.** An open session holds the field's value merged with its pending typing, whoever wrote the field.
7. **Callers.** Kit keeps one session per editor. An undo shows in open editors.
8. **Node state granularity**: one node-state write renders one node again.
