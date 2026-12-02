# The public reads a public thing's dependents but not what it holds
> Summary: The public's read counts for carriage only by its own grant on a thing's independent (spec/sync-set.md §2 T's keys open). So a thing minted with a public thing is public while dependent and stops being public for strangers once it gets its own keys (its first grant, say to a co-editor). Needs a design change.
> Priority: normal
> Tags: tess-call, sync, spec, engine

Rule broken: issues/behaviour-depends-on-own-keys.md. X is public (a read grant to the public); D is minted with X and held by X.
- Checked (unlanded probe, osis-sync `public.rs`, the locator test `a_stranger_redeems_a_locator_to_a_dependent_*` with D made independent): a stranger redeeming a locator to D reads it while D is dependent (`Some("d2")`), and nothing once D is independent (`None`). A locator made earlier stops working when D is promoted.
- Cause: counting the public's read through holders was rejected (notes/stubs.md, The public: a reader of T cannot found X's grant on D, which is in D's bodies, not under T's sync ID). For a dependent, X is D's independent, so the public's own grant on X counts.
- For anyone else, reads through holders count (a grant on X reaches D' by the record grant): only the public's clause has this gap.

For Tess. Options:
1. The public's read counts through holders where the chain is founded from what the unit carries: D''s record grant is in its record, so X's grant to the public and D''s record found it while the record grant stands. Grants written later (the chain through a granted holder) stay out, which is still a dependence-free rule.
2. Promotion of a dependent of a public thing grants the public on it too. Hides the rule in a write, and a later removal of the public from X does not reach D'.
