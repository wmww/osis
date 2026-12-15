# A holder's readers download every box of it
> Summary: One cause: every member's role data costs every reader. Every reader of a thing fetches every box of each of its rotations (a removal from m holders costs the network m squared), and a node joining a chat fetches and judges every member's role commits before the newest page, every member costing every node tens of KB stored.
> Priority: low
> Tags: sync, engine, keys

A face of issues/work-grows-past-change.md.

1. **Every box to every reader.** A rotation's boxes page (spec/crdt.md §8), and a commit applies only once every page is fetched. Nesting (notes/principles.md Core permits) cuts m per level and leaves the top level's rotation to every member.

Directions (design work, model first):
- A node that may not rotate a thing applies its rotation with only the pages holding its boxes (unfetched pages are a may-hold state, spec/sync-judgement.md §3); what rotators, re-sealers and the stale-box rules read of the other boxes decides how far this goes.

## Baseline
By design, before any change here (counted in the engine by `thing_cost::what_a_reader_costs`; figures in notes/thing-cost.md): a member granted on H is one commit every reader of H downloads; a member removed from H is H's rotation, a box per remaining holder (about 5 KB per writer, 2.7 KB per reader), downloaded whole by every reader of H, so m members cost the network about m² boxes per removal (a few MB per member at 1,000). Claims page (spec/wire.md §5 Claim pages), so nothing caps direct members; nesting cuts m per level and leaves the top rotation to every member. Every thing H holds a role on by grant rotates too where its epochs are random (lazily, by stale boxes, spec/keys.md §3 Derived and boxed roles): required for confidentiality (notes/test-scale.md Cost goals), so candidates are judged against it.

## A chat's join and add cost O(members)
A node joining a chat fetches and judges every member's role commits before it reads the newest page, and every member costs every node tens of KB stored (its first commit, its add, its `keys.0` states, the blob copies of each under the unit). Last counted on an older build: recount first.

- **A joiner**: linear in members (each member's role commits) plus a stamp check per message listed. Recount how often a received commit's body is opened and its header decoded (an older build did each more than once: work done twice, not growing).
- **An add at a node**: loads several pages of `secrets.0` (`ingest_secrets_keys`).
- **Store per member at every node**: a member needs only its record's `created.0` and `keys.0` at a reader, but every node keeps its first commit, its add and its `keys.0` states, and each again as a blob under the unit (one commit stored twice: notes/thing-cost.md, Over real sync).

Fix by recounting at n and 10n members (counting by work at n and 10n: notes/principles.md), then cutting what scales with members and is not needed.
