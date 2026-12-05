# Strict model violation: an admin's plant splits a sync-only node's storage
> Summary: After an admin's plant (a box and a step on Y with no keyset), a node reading none of Y's role commits (sync only) still counts Y independent, so it syncs Y under a unit nobody else writes. Reads stay right (held-model: "it splits storage, not reads"), but that node keeps rows nobody else can attribute. Hostile admin only.
> Priority: low
> Tags: engine, sync

Its held-model test went with steps (notes/dependence-proposal.md Build order 2a). A violation of the strict model, kept until a rule lets a sync-only node judge independence like a reader.
