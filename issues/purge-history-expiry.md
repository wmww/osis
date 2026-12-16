# Bring history, purge and expiry to vision
> Summary: What vision/abstract-model.md (History, Purge, Expiry) asks for and spec and code do not do yet, the rules that should fall away with it, and what to check before building.
> Priority: normal
> Tags: spec, engine, retention, api, crdt

## What changes
1. **Three purges.** One delta; everything replaced before the purge; the whole aspect. Today: by commit, by author, whole aspect. By author goes. Everything replaced is new.
2. **Purging one delta** is refused, at the node making it, unless the delta is in accessible history. With history kept, the current value's deltas are. Other nodes do not check this: a purge that arrives late still deletes what is left.
3. **Purging a delta of the current value** undoes it in the same commit. What it replaced comes back only where still in history, by an ordinary edit every node gets. So no node works out an older value for itself, and the result does not turn on who compacted.
4. **Everything replaced** deletes only what is no longer part of the current value, in part where a delta is replaced in part. It never changes a read. An edit the purging node had not seen still merges.
5. **Who may**: whole aspect and everything replaced need admin. One delta: by its own baked setting.
6. **History**: none, for a duration after replaced, or forever. The calendar date (`until`, and both bounds together) goes. A signal's duration counts from its fire.
7. **Expiry** can be overridden per delta. Today one commit has one expiry, so a write touching two aspects with different defaults is refused.
8. **Purge on replace** is in the delta, and a delta can override the setting in the engine (`Mutation::purge_on_replace`). The public API has no way to say it yet.

Already so: an expired delta leaves the value as if it had never been made, and a write is replaced only by one lasting at least as long (spec/crdt.md §4.8).

## What should fall away
To be shown, not assumed:
- purge by author: its request form, `MAX_AUTHOR_ITEMS`, the huge single transaction (issues/long-aspect-cost.md, 1);
- a forgotten commit's kept name (spec/history.md §12, `retention/names.rs`): a purge can no longer name one;
- the re-snapshot duty after a purge (issues/content-rules.md, 3), if nothing reads again by itself;
- `Facts` in snapshots, if no purge judges a write inside a snapshot by its own setting;
- the kept-until-T clauses of spec/history.md §3 and §4.

## To check before building
- Undo refuses today where what it would restore is not kept. A purge must go on, and leave empty what it cannot restore.
- A node that gets the purge but never had the delta, and one that had it, read alike: values, maps, lists and text, with concurrent edits inside and beside the purged part.
- Text and lists: other writes placed next to a purged element still need its place. What may stay of it, and does that reveal anything?
- A purged delta that had replaced something still in history: is that older delta current again, or only its value by the purge's edit? What do history listings show?
- Purging a delta that an expiring one covers, and an expiring delta that is current.
- A purge whose commit is cancelled by a removal takes its undo with it. That is the removal question (issues/keys-permissions-rethink.md), not to be solved here.

## What the code showed
Found building purge on replace into the delta; read unless marked run.
- **`Facts` stay needed for purge on replace.** A snapshot carrying a marked write must go once the write is replaced, though its commit was forgotten. Only `Facts` say the write is marked (run: without it the old value stays). If no purge judges by them, they shrink to that one bit.
- **The re-snapshot duty has two other users**: a grant without history (spec/keys.md §17) and a fallen ephemeral snapshot (spec/sync-compaction.md §2). Dropping it after a purge removes three calls and `may_bring_back`, not `retention/resnapshots.rs`.
- **Leftovers have one use beside reads**: a snapshot that lost a write to a purge is deleted at stores and never logged. If it was the only body with the other live writes, nothing gives a new reader those until a writer snapshots again, which is the duty. Dropping the duty needs another answer here, for values nobody meant to purge.
- **Undo by what could have been replaced**: it refuses where any earlier part on the aspect is out of history, since a write does not record what it replaced (spec/history.md §14). A purge that undoes must not inherit that refusal. A part purged on replace now blocks undo by its own mark; one forgotten blocks by `Indexes::forgotten`.
- **A setting and content in one write**: the content takes purge on replace from the setting beside it, but not its default expiry, which is read only from a setting already held.

### More results that turn on compaction
None is new. Dropping bodies only under a snapshot changes when the first two happen, not whether.
- Purge of B, which replaced A: A reads again where its body is held, else nothing. Also where A was marked purge on replace and the node had no cover yet.
- The history list, with no history kept: the one write that is the current value is listed until it is compacted, then not (run: core/osis/tests/it/listing.rs).
- Undo, with history turned on after A was written: undoing B restores A, but is refused once A was compacted and forgotten before B.
