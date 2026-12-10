# roles-model disagrees with the spec on snapshots, and one honest world fails
> Summary: roles-model `paths` lets an addendum vouch for a compaction snapshot, which spec/validity.md §2.3 and osis-perm refuse (1,194 of 200,000 random worlds read differently); and `paths-tiny-honest-writers` world 176859 fails `forgotten` under today's rules with no addendum involved, where the README reports no failure at 1M worlds. Both untraced.
> Priority: normal
> Tags: tests, perm

Found while measuring the smaller form of addenda (issues/spec-rewrite.md item 9). roles-model is osis-perm's oracle (notes/test-design.md), so the first makes it no oracle where addenda meet snapshots: bring the model to the spec with the addenda build. The second: replay the world, then either a rule fault model and walk share, or a README figure from before a rule changed.
