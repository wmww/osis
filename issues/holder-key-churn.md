# A large roster costs every reader
> Summary: Every reader of a thing takes every box of each of its rotations, so removing one of m actors costs the network m squared, and a node joining judges the whole roster before it reads the newest page.
> Priority: low
> Tags: sync, engine, keys

A face of issues/work-grows-past-change.md. Figures: notes/thing-cost.md.

- **Boxes to everyone.** A rotation writes one box of over 1 KB per reading actor, and a part applies only once all its pages are here. Nesting actors cuts this at each level but the top. Direction, to model first: a node that may not rotate takes only the pages holding its own boxes. What writers read of the others' boxes (spec/keys.md §4 Due, §6 Left out) decides how far that goes.
- **Joining.** A joiner fetches and judges the whole role timeline, and the log of every actor on the roster. Count again at n and 10n members, then cut.
- **Untested**: that a rotation for thousands of actors stays within `MAX_BLOB`, its part paging as any.
