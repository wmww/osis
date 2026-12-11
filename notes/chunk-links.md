# Links name their pieces; no list does
> Summary: Why no header or snapshot lists the blobs a commit links: a dropped body's links are what its drop frees, judged per thing against what the node still holds.

Tess's goals: no size cap from lists, small snapshots, one mechanism; a node that cannot read learns no tree shape (which pieces belong to which commit, which pieces edits share).

## Principle
A link is what reads its blob. A piece goes once no held body or live state of its thing links it (`State::reach`, `engine::tree_refs`); a writer of a unit carrying the thing deletes it at stores by the head write key (spec/sync-store.md §6), the Delete naming the piece salt its thing gives it, the one thing a store checks about the piece.

## The link
- `LINK := [content hash, blob ID, suite || key, salt]` (spec/data-model.md §5, §6) everywhere a LINK stands: value roots, tree-node children, page links, link pages, header lists, a linked frontier.
- A piece's prefix salt is its **piece salt**, `kdf("piece salt", d, blob key)` (spec/crypto.md §5), d its thing's dedup secret: fixed by its framer and covered by its blob ID, so a holder of the blob and the link tells whether the blob is a piece of the thing being walked, whatever the link claims. The link's salt field is now derivable (issues/link-salt-from-key.md).

## Reuse
- A reused piece keeps its blob and prefix: the new parent copies the old link verbatim. When to re-encrypt: spec/sync-store.md §1 (class, expiry), judged on the held prefix. A piece not held is written afresh.

## The freed judgment
- A drop (cover, own replace, purge, expiry; not invalid: a holder judging it valid, or its author once valid again, still logs it) puts the body's links in a durable per-thing freed set, then drops the body.
- Each freed link is judged when its delete is sent, against the sources of its thing held then, never once at the drop (a body fetched again or a new reuse in between keeps the piece with no extra rule; held-model step 0 found this). Linked: kept. A held blob that is not the thing's piece by its salt: left alone. Else a node's links join the set (nodes are immutable, so the walk stops at shared nodes), its bytes go here and it is deleted at each source keeping a unit of the thing unread whose stream shows it (notes/sync-read.md Freed links).
- A judgment needs every node blob on the way; one no copy of which is left blocks that thing's judgments at that node (`Trees::missing`). A chunk is judged without its bytes: deleting a dropped 1 GB value needs its node blobs, about 0.3% of its bytes.
- A judged link keeps no key, so a dropped body's pieces are unopenable at once (spec/sync-compaction.md §1 freed links); it keeps its piece salt in the link's salt field, so bytes held after the judgment that do not bear it end the row (`Engine::freed_link`).

## What replaced each list use
- **Fetch and memory gate**: by walking what a commit links (`apply/walks.rs`, `Engine::blob_wants`); the gate is staged (commit blob, pages, roots' claimed lengths), lengths are claims enforced as resolved (spec/wire.md §6).
- **Logging**: a body's walk (`Engine::body_links`).
- **Trigger** (spec/sync-compaction.md §1): a body weighs the tree its links free (a walk stopping at blobs a live state links); the estimate grows per join by what the unlinked trees hold beyond the linked ones (a level-aligned walk, flat in value size); a snapshot weighs its encoded state alone.
- **Repair** (spec/sync-store.md §1): read judges each piece of an own body as the sources' streams show it deleted (notes/sync-read.md); `Engine::relink` asks only the commit's things whether their live states link it (notes/engine-paged.md).
- **Relay-only commits** never page (spec/commits.md §2): a delta linking a page is bad input (`verify::NoPages`).
- **Commit size**: no list bounds it; one commit blob (`MAX_BLOB`) does, which Tess judged ample (notes/whole-commits.md).

## Security, per attack class
- **Link to another thing's piece** (a writer of t1 links t2's blob, verbatim or with hash and salt forged under t1): a holder of the blob sees t2's piece salt and drops or deletes nothing through it. A deleter not holding a chunk computes t1's piece salt from the link's key and names it in the Delete; the store holds the blob and compares its prefix, which t1's writer cannot make t1's (the blob ID covers it). The judgment is per thing, so t1's link keeps nothing of t2 alive. The cause this closes: a link is its writer's claim, so a delete may carry only what the deleter proved, never the blob ID alone.
- **Deleter lacking the tree**: deletes nothing until it holds the nodes. If every copy of a node is gone, its subtree stays until expiry.
- **Removed reader**: deleting needs a head write key of the unit; lost access discards its freed set.
- **What a storing node learns**: per-piece deletes; no list whose length tracks how many blobs a commit introduced or a value links.
- **Across units**: a piece under G1 and G2 is one blob with one entry per unit; a delete removes one entry.

## Rejected
- **Parent/child refcount at the storing node**: a node keeping it in a blind store would learn tree shape.
- **Bottom-up delete rounds**: round timing shows a node keeping it in a blind store which blobs are interior. A durable freed set covers crashes.
- **Snapshots stop listing, deltas keep their list**: keeps a per-commit cap and two mechanisms.
- **Re-encrypting every reused piece**: O(value) per edit, ends reuse.

