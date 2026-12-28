# Findings of the reference models
> Summary: What the models of paths and of evidence found that still binds the design of permissions and sync, by number, as code and notes cite it.

The models are oracles written from spec/, never from code (notes/testing.md, Models). Gaps in the numbering are findings whose rule is gone.

## Paths
From roles-model (core/test/roles-model/README.md). How acts stand or fall: notes/studies/what-stands.md.
1. A role write the revoke's list does not name falls, whoever else received it: no rule over the held set tells the hostile key's world from the honest one (notes/revoking.md, Nothing vouches for a role write).
5. A reader reads a revoke's whole list, never one thing's part of it, which would read listed writes as unlisted.
10. No addendum counts for a commit of its own author: else a revoked node vouches for its own backdated writes through another path.
19. A revoked admin heard before its revoke can lower the revoker and re-grant it, dropping a co-admin's grant: no worse than revoking the co-admin while heard. What the revoke's result should name: issues/revoke-result.md.
24. No revoke's authority rests on a may-grant grant: one gives below admin.
26. **The cover window** (accepted): a cover by a writer not yet holding a revoke carries the revoked party's late write for good. Rejected: judging carried writes by their own facts, which makes every snapshot state each carried commit's facts.
41. **Open**: no addendum vouches for a purge request (spec/history.md §2), so a request only a witness received in time falls with its writer's revoke. The fix is modelled but off (`Rules::purge_addenda`: an addendum by whoever has the class's role vouches for a request as for content): issues/addenda-gaps.md.
44. A cut's list answers for that cut and, where it took down a re-grant, the earlier cuts of its own grant alone. Answering a cut of another grant of the path, any later revoker of a writer of A revives what A wrote through a thing it had lost; answering its own cut alone, a lowering takes back a write a re-grant restored that its lowerer listed; answering earlier cuts without having taken down a re-grant, a cleanup revoke after a leave brings back a write its lowerer read invalid.
46. The revoker keeps its own path against an end the revoked party put on it by leaving that write out (notes/write-path.md, The list is its writer's); so no last-admin rule every node judges is needed.
54. May-grant is a flag; a lower level is an arrangement: without reading every hop before the last, a party revoked from a thing still grants through it.
55. Keys are a grant like any, the key hop first on every path: without it, a lowered key's commits stand unaudited.

## Evidence
From held-model, retired (`git show a3678cccca:core/test/held-model/README.md`). It judged, per unit, each reader against a node holding everything but the grant writes the unit lacks that no honest node syncing it holds.
1. **The gap**: lazy delivery reaches no further than an honest node holding the revoke (or the grant) and syncing the unit: issues/revoked-key-writes-show-far.md.
2. Copies are a function of current holdings, never placed once: placed at logging, a reader pends for good when a thing leaves the unit, a revoke no body needed never arrives, and copies outlive what needed them.
5. A verdict on partial evidence is provisional: no rule over the held set tells partial from complete evidence, so verdicts are final only after a complete pass, and store deletes wait for one.
6. A lowering is evidence of every commit its verdict reads, not only those it lists: else an unnamed invalid commit pends for good once the named one is forgotten.
8. A split commit brings each thing's evidence only to that thing's unit.
9. A commit's grant writes on one thing apply together, so evidence of one brings every grant write on each grant the commit sets, creations included: else a revoke of two actors waits for good.
11. The closure takes grant writes of any validity on used grants and trusts stated paths: a non-admin's junk grows it. Taking only what could apply leaves such writes pending for good.
12, 33. A body judged invalid is dropped at once and can be lost though a node holding everything shows it; waiting for a complete pass would only narrow this.
25. Only a revoke waits for the creation of the entry it resets.
26. As paths 44.
41. Logging is every syncing node's, not a writer's: a node that cannot stamp a unit still brings what its required set takes (a role commit needs no stamp, spec/sync-store.md §3), which closes the gap where some node reading the unit holds the revoke.
42. A write's key hop brings the grant writes on it; a key hop no held write puts pends, never judges invalid.
