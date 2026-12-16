# A blind store tries only some combinations of fork sides
> Summary: A node keeping a thing in a blind store reads it once per way of trusting the forks that reach it, up to `SIDES_MAX`. Past six forks it knows nothing of the rest: it gives nothing by them, and takes no delete but one by the key actor that stamped the entry. A removed admin can make that many forks.
> Priority: low
> Tags: engine, sync, perm, security

spec/sync-store.md §3 allows the bound, so nothing is served wrongly; members of an untried side are refused until forks end. Why a store reads every side: notes/forks.md, Blind stores.

Rejected: **taking one side** (with no order to go by it takes the backdater's); **the peer states its side** (stores learn each peer's choices, and one store pulling from another has none); **trying only coherent sides** (actors a removed admin added, removing each other, still give 2^k).

A way out would judge each operation by what it names instead of by every side: a stamp by its path, a challenge by its keys. Not studied since keys and paths took their present form.
