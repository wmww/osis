# A kept-unread thing reached through a holder the node reads
> Summary: a node keeping S unread tests the claim keys only of holders something it can read names (its own things, its accounts, a stub, a sync-only cut, a signal, a claim that gave it a secret); a holder M it reads that holds a role on S is named only by S's role entries, which it cannot read, so it never reads S through M (spec/sync-set.md §2 Own things says it does).
> Priority: normal
> Tags: sync, engine

Repro (ignored): `public::a_node_keeping_a_thing_unread_reads_it_through_a_holder_it_reads_spec_sync_set_2`. Node 1's account B reads X, X holds read on Y, and B holds sync on Y and strongs it. Node 1 reads X and keeps Y unread: `Engine::claimants` (core/engine/src/sync/set.rs) lists Y's key holders as node 1 reads Y's roster (none: unread), and nothing else names X for Y. The same with the public in B's place (the public reads X). The differential's reference keeps Y unread too, so held-model's closure has the same gap.

Who knows X holds Y: only Y's readers (Y's roster). A sync-only cut in B's unit would name X (B reaches Y through X), but its loggers are B's readers, who do not read Y's roster (spec/permissions.md §4 Stub).

Options:
- A node keeping S unread also tests the claim keys of every holder actor it reads. Simple, but O(holder actors read) DH per kept-unread S per head move, and per claim block taken.
- Y's readers tell B's readers which holders reach Y for B: a reader of Y writing a grant to B (or a step) names in B's sync claim the chain holders from B to Y, as a sync-only cut does; this goes stale when a chain holder is granted later.
- The model: "as the node holds them" (spec/sync-set.md §2) read as "as it can read them", so a sync holder's role is what its own grants give. That makes a role depend on which route a node holds S by, a requirements question.
