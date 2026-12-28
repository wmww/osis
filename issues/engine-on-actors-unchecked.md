# The engine on actors: what nobody has checked
> Summary: Left of building actors with keys in osis-engine: mended places with no test shown to fail without the mend, a succession that waits for a page, and facts that may be read too early.
> Priority: normal
> Tags: engine, keys, tests

- **No mutation run** over what was mended while the stories of actors were made to pass (`actors.rs`, `links.rs`, `words.rs`, `keys/`): that each mend's test fails without it.
- **A succession goes as two blobs.** What it tells is padded to 64 KiB, so it is a page beside the commit, and who takes a key unit fetches that too before it goes by the new keys. Kept under the paging threshold, the commit alone would do.
- **By reading, not run**:
  - a succession's inner author is read as perm is given the succession; opened later it touches the commit (`seeds::open_inner_author`). Whether every such case does.
  - `Perms::moved` stamps an actor whose succession went only if perm names it in `Changed::signed`.
  - `make_actor` and `act::ready` do not look at whether the pass has ended.
