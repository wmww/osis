# An ephemeral list edited repeatedly never sheds its older writes
> Summary: compaction's superseding (spec/sync-compaction.md, Superseded parts) excludes `Seq` and `Bag` superseders, so an ephemeral list or bag whose element is edited again and again keeps every older write until expiry. The exclusion exists because checking a new sequence write against all the author's earlier ones would cost per write what the author has written there.
> Priority: normal
> Tags: engine, crdt

Direction: supersede by element: an index from (aspect, element dot) to the author's writes on it, so a new write finds what it supersedes by lookup, in proportion to the element's own writes; then drop the exclusion. Zero growth for repeated edits is the property (issues/zero-growth.md).
