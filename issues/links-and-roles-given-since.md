# A link and a role somebody has already
> Summary: Lowering somebody who joined by a link leaves the link working, so they can have the higher role again; and a link giving more than somebody has is not joined: redeeming waits for an hour and fails.
> Priority: normal
> Tags: security, osis, engine

Run on two nodes, both found beside a revoke that left the link (spec/links.md §3, mended):
- **Lowered**: an admin makes Bob's role read where he joined by a link giving write. Bob has the link's text, so he leaves and joins again, or joins as another actor, at write. Revoking him ends the link for just this reason; lowering him below what the link gives should too. `give` in core/osis/src/share.rs is where to ask it, `Engine::revoke_joiner` what makes it (today to no role alone).
- **Raised**: whoever has read, redeeming a link that gives write, stays at read. `grant_history` (core/engine/src/flows/grants.rs) refuses a may-grant grant where there is any, while spec/permissions.md §2.3 lets it give more, and `gives_no_more` has the redeem wait for it. A link giving admin does raise. Goes with item 50 of issues/spec-rewrite.md.
