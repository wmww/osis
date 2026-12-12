# A removed node is told stranded before it is told it lost access
> Summary: A node removed from a thing (or lowered to sync) while away, coming back, fires `stranded` on that thing (by the remover, `LeftOut`), then `lost_access`. Stranded tells a reader it waits for someone to re-seal it; a removed node waits for nothing, so the first notice is wrong. Cause untraced.
> Priority: normal
> Tags: sync, engine

**Seen**: osis `promises::a_removed_reader_reads_nothing_written_after` (node 2 removed offline, back: its fires are `Stranded { thing: t, by: {node 0, LeftOut} }` then `LostAccess { t }`), and in most world tests removing a reader; osis-account `a_removed_node_no_longer_acts_through_its_client` (the account thing); a link joiner removed (`a_link_joiner_removed_and_granted_again_dials_the_links_peers`, the link's thing).

**Also**: a node beside a fork's parties is told stranded on the forked thing by a party's rotation (`LeftOut`), where it holds the other side's epoch excluded, not lost (world driver seed 622850199168; Interim in `World::fork`).

**Guess**: the node's complete pass of t ends holding the rotation that left it out before it applies its removal, so it judges itself a reader without the current epoch (spec/sync-status.md §4); or it applies the removal but status still counts t as read.

**Direction**: a node holding no read role on the thing is never stranded on it (no notice, no status). Then drop the Interim allowances naming this issue (`World::removed_from`, the two tests above).
