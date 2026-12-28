# Decode bounds
> Summary: The one rule for memory when decoding or reading: bounded by the bytes the author delivered or the reader's own bound, never by what the input names; how each input keeps it.

**Rule** (spec/sync.md §2, Bounded input): what a node holds of an input is a fixed multiple of the bytes its author delivered, or at most the reader's own bound for what it asked to read. It is never what the input names, claims or shares with other inputs. The decoder enforces it where it allocates; callers pick no numbers of their own.

## How each input keeps it
- **A value in a blob or message**: at most about 56 B per byte. A promised length is checked against the bytes left before anything is allocated.
- **A delta's pages**: a page at a time, with items counted before the page is checked (`MAX_PAGE_ITEMS`).
- **Link trees** (`osis_crdt::LinkTree`): each page is checked as it comes, in any order, for its shape: two links or more, leaves at one depth. Depth, and so fetch rounds, stay near the log of the pages delivered. Each blob is fetched once, and nothing more of a refused tree is fetched. A full check goes on past a missing page, so a tree is refused alike whatever is missing.
- **A large value or a state read whole**: charged against the reader's bound before each piece is decoded, then `TooLarge`. The charge is the greater of stored bytes and decoded size. A map of small entries decodes to about 100 times its value's bytes, so its whole read is refused early: read it by path.
- **A state read for itself** (presence, references, a snapshot): a piece at a time, never joined into the cache.
- **Linked header lists**: each list's tree is keyed to its own commit, so no small commit can name another's large list.
- **A lowering's list**: one shared copy, 32 B an entry.
- **A peer's filter**: held as sent, about 1.3 B an entry.
- **Depth**: a value nests at most `MAX_VALUE_DEPTH` as read, and a link gets only the levels left where it stands.

## Rejected
- An item cap on large values read whole: an item count is not memory, and the reader's byte bound already caps it.

## Left
- No node-wide budget over all connections (issues/resource-limits.md).
- Two reads still hold a nested paged state whole (issues/paged-state-loaded-whole.md).
