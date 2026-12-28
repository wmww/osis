# Many grants on a thing cost every reader
> Summary: Every reader of a thing takes every seal of each rotation, so revoking one of m actors costs the network m squared, and a node joining judges all role commits before it reads the newest page.
> Priority: low
> Tags: sync, engine, keys

A face of issues/work-grows-past-change.md. Figures: notes/thing-cost.md.
- **Seals to everyone.** A rotation writes over 1 KB per reading actor. Nesting things with actors cuts this at each level but the top. Direction, to model first: a node that may not rotate takes only the pages holding its own seals. What writers read of the others' seals (spec/keys.md §4 Due) decides how far that goes.
- **Joining** fetches and judges the whole role timeline, and the successions of every actor on the grants. Count at n and 10n, then cut.
- **Untested**: that a rotation for thousands of actors stays within `MAX_BLOB`.
