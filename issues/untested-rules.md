# Rules no test catches
> Summary: Rules whose plant (`tools/mutate.py`) fails no test, one section per crate: each wants a small test that fails without the rule, or the rule shown redundant and removed. A surviving plant shows the tests are blind, not that the rule is dead: decide by reading every path that reaches it.
> Priority: low
> Tags: tests, sync, crdt, store, perm

## osis-crdt
- `seq_lin` `follow_in` on a paged state: dropping `cuts` from the rows looked up ahead (`cuts.iter().chain(runs...)`) fails no `pages::tests::` test. Cost only (a cut's miss fails the follow, and the sequence rebuilds), and only where a cut's block is loaded by nothing else the follow looks up; a test counts the passes of a paged follow whose cut sits in a block no run, flag or move touches.

## osis-store
- `btree.rs`: a value above a quarter page goes to overflow pages (`val.len() > u.page_max() / 4` planted as `/ 2`), and a page splits only past `page_max` (`page.size() <= u.page_max()` planted as `<`): neither fails an osis-store test. The first fixes how many entries a leaf holds (a test counts the overflow slots a value of a quarter page plus one takes); the second costs a split only.

## osis-perm
Plants (timeline.rs, graph.rs, types.rs) that fail no osis-perm, osis-engine or osis-keys test but the two already listed in tools/known_failures.txt (osis's own tests not tried):
- `standing_since`, `standing_since_all`, `standing_on_holders`: each `v.is_some_and(|e| !e.says_retain())` planted as `v.is_some()` (a retain grant counted as standing).
- `lowered`: `(*r).max(e.role)` as `e.role`, and `e.role < *r` as `<=`.
- `audits`: `*r == Role::Admin || new.is_some_and(|v| v.may_grant)` without the admin clause.
- `edges_at`: `self.paths.closed_by_part(&g, at)` as `false`.
- `key_grants`: `ts.is_none() || e.alive_at(ts)` as `true` (an expired key grant listed).
- `merge` (two updates of one reading): the grants' `min` and the cuts' `max` each planted as the second update's key.
- `lowered_unaudited`: `v.filter(|v| v.lets_grant())` as `v`.
- graph `set`: a record grant's explicit copy kept (`*e != RECORD_GRANT` as `true`).
- types `earliest`: `a.min(b)` as `a.max(b)`.

## Covered so far
Swept this way, survivors fixed or listed above: osis-commit (validate, verify, header, path, tree, lists), osis-proto, osis-blob, osis-store (btree, overlay, record, nodelog, cipher, root, file), osis-perm's timeline, graph and types (a sample). Not yet swept: osis-base, osis-crdt (beyond its section), osis-transport, osis-store's pager and store.rs.

## osis-sync
- **`Engine::blob_awaits_secrets`** parks an entry under every thing whose section of its blob did not open, held part or not; planting the old clause back (only parts counting missing, `body_missing`) fails no sync test nor 6 differential seeds. Its case: a part held from another blob (a certificate copy) goes missing with no move of the entry (dropped as access is lost), and the thing's secrets come back later: only the parking reopens the entry. A test builds that by hand.
