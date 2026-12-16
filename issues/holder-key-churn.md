# Every holder's role data costs every reader
> Summary: Every reader of a thing downloads every box of each of its rotations, so a removal among m holders costs the network m squared, and a node joining a chat judges every member's role commits before it reads the newest page.
> Priority: low
> Tags: sync, engine, keys, keys-rethink

A face of issues/work-grows-past-change.md. Counted by `thing_cost::what_a_reader_costs`; figures in notes/thing-cost.md.

- **Boxes to everyone.** A rotation writes a box per remaining holder, 5 KB for a writer and 2.7 KB for a reader, and a commit applies only once all its pages are here. A thousand members make each removal a few MB for each of them. Nesting holders cuts this at each level but the top. Direction, to model first: a node that may not rotate applies a rotation with only the pages holding its own boxes. What rotators, re-sealers and the stale-box rules read of the others decides how far that goes.
- **Joining.** A joiner fetches and judges every member's first commit, add and keysets, and every node stores them for good, each twice (as a commit and as a blob). A member really needs only its record's `created.0` and `keys.0`. Count again at n and 10n members, then cut.

Not checked since bd9cef40c5.
