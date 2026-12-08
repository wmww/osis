# A holder's readers download every box of it
> Summary: One cause: every member's role data costs every reader. Every reader of a thing fetches every box of each of its rotations (a removal from m holders costs the network m squared), and a node joining a chat fetches and judges every member's role commits before the newest page, every member costing every node tens of KB stored.
> Priority: low
> Tags: sync, engine, keys

A face of issues/work-grows-past-change.md.

1. **Every box to every reader.** A rotation's boxes page (spec/crdt.md §8), and a commit applies only once every page is fetched. Nesting (notes/principles.md Core permits) cuts m per level and leaves the top level's rotation to every member.

Directions (design work, model first):
- A node that may not rotate a thing applies its rotation with only the pages holding its boxes (unfetched pages are a may-hold state, spec/sync-judgement.md §3); what rotators, re-sealers and the stale-box rules read of the other boxes decides how far this goes.

## Baseline
Measured in the engine (the commits of `grant`, `lower` and `ensure_rotated` packaged as `thing_cost::what_a_reader_costs` packages its grant: holder H with m writer members, H write on X, X's roster its admin and H; sync entries and stamps not counted), with notes/thing-cost.md:

| event | bytes | who downloads it |
|---|---|---|
| a member granted on H (read) | one commit, 4.0 KB | every reader of H; nothing below H |
| H granted write on X (granter holds H's secret: symmetric boxes) | one commit, 2.1 KB (`secrets.0` 1.15 KB) | X's syncers |
| a member removed from H | H's rotation: 2.7 KB + 4.9 KB per remaining writer (12.5 KB at 2 holders, 32.2 KB at 6; a reader's boxes are 2.7 KB) | every reader of H, every box of it (a commit applies only with all its pages, spec/crdt.md §8) |
| H's content changes | the change | every syncer of H's unit, path users included |

So with m members and k things H holds a role on by grant, one removal costs, by design and before any change here:
- **H's rotation, in m**: 52 KB at 10 members, 4.9 MB at 1,000 (2.7 MB if they only read), downloaded by each member: m times that across the network. Claims page (spec/wire.md §5 Claim pages), so nothing caps direct members; nested three deep at fan-out 47 a removal costs every member the top rotation (about 230 KB), and the members of the two holders below it theirs.
- **A rotation of every thing H holds a role on by grant, in k** (things minted with H whose epochs are derived move with H's and need none, spec/keys.md §3 Derived epochs): lazy (stale boxes, spec/keys.md §3 Derived and boxed roles), 11.7 KB or more each, required for confidentiality (notes/test-scale.md Cost goals: "in proportion to the rosters of what it could read"). Fundamental; candidates are judged against it.

## A chat's join and add cost O(members)
A node joining a chat fetches and judges every member's role commits before it reads the newest page, and every member costs every node tens of KB stored (its first commit, its add, its `keys.0` states, the blob copies of each under the unit). Measured on an older build: recount first.

- **A joiner**: linear in members by constants (each member's role commits, about 16 KB) plus about 0.1 ms per message listed (the stamp's signature most of it). Recount how often a received commit's body is opened and its header decoded (an older build did each more than once: work done twice, not growing).
- **An add at a node**: loads several pages of `secrets.0` (`ingest_secrets_keys`).
- **Store per member at every node**: a member needs only its record's `created.0` and `keys.0` at a reader, but every node keeps its first commit, its add and its `keys.0` states, and each again as a blob under the unit (one commit stored twice: notes/thing-cost.md, Survey).

Fix by recounting at n and 10n members (counting by work at n and 10n: notes/principles.md), then cutting what scales with members and is not needed.
