# A late purge of a replacer reads differently by arrival order
> Summary: Under purge on replace, a body dropped as covered stays dropped when a purge of the write that replaced it arrives later, so that node reads nothing while a node given the purge first reads the replaced value: a read that depends on arrival order, for good. spec/commits.md §5 Covered allows it. Tess's rule (a purged write affects no read) points to restoring the value everywhere, purge on replace's erasure to reading nothing everywhere: which is the question.
> Priority: normal
> Tags: held-model, retention, tests, tess-call

Found by held-model `props::late_commit_converges_after_repair_large_spec_commits_5` (tools/known_failures.txt). The case, one aspect with purge on replace: A writes "e"; B resets the aspect; S, a snapshot, copies B's reset. The node drops A under S. A purge of B then arrives: S stays held as its leftover without B's reset but still counts as carrying A (spec/permissions.md §5.2), so A is never missing again and the node reads nothing. A node given the purge first judges A against the stripped S, keeps it and reads "e". Held-model and the engine both follow the spec ("once dropped, a purge that later falls ... restores nothing beyond those copies", spec/commits.md §5 Covered).

Under purge on replace every honest node drops A, so after a late purge of B no node may hold A to fetch: no fetch rule fixes it. The read must be made order-free by rule.

**Question for Tess**: what does a purge of B read where B's replacing purged A on replace?
1. Nothing, everywhere: A counts as replaced (and so purged) once B replaced it, whatever later happens to B; the node given the purge first drops A too. Purge on replace keeps its property; "purging brings back what it replaced" does not apply to what purge on replace already erased.
2. "e", everywhere: purge on replace keeps A recoverable (e.g. the cover keeps A's writes as dead copies a purge of B revives; a format change), so the option no longer erases replaced data promptly.
