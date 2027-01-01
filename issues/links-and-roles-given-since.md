# A link and a role somebody has already
> Summary: A link giving more than somebody has is not joined: redeeming waits for an hour and fails. And a question: whether lowering one joiner should end a link others were given too.
> Priority: normal
> Tags: osis, engine, tess-call

- **Raised**, run on two nodes: whoever has read, redeeming a link that gives write, stays at read. `grant_history` (core/engine/src/flows/grants.rs) refuses a may-grant grant where there is any, while spec/permissions.md §2.3 lets it give more, and `gives_no_more` has the redeem wait for it. A link giving admin does raise. Goes with item 50 of issues/spec-rewrite.md.
- **For Tess**: revoking one who joined by a link, or lowering them below what it gives, ends the link (spec/links.md §3), since they may have kept its text. Whoever else was given the link and has not joined then needs a new one, and nothing tells them or the sharer so. The other way is to keep the link and let the sharer choose, with the lowered one able to come back until then. Is ending it right for a link meant for many, such as one on a poster?
