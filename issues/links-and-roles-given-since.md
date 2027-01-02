# A link and a role somebody has already
> Summary: Somebody made a reader can come back as a writer by a link, where the admin who did it does not have that link, or where they made one themselves as an admin. A link giving more than somebody has is not joined.
> Priority: normal
> Tags: osis, engine, security

## Somebody lowered comes back by a link
Bob joined by a link that lets people write. Alice makes him a reader, and he may still have the link. As built:
1. The link stops working for everybody, those who have not used it yet among them, and nobody is told.
2. Where Alice did not make the link, it goes on and Bob can come back (run on three nodes, lowered and revoked): only the nodes of whoever made a link know that it is one.
3. Where Bob was an admin and made a link himself, he can come back by that as an admin (run).

**To be built** (issues/design-pass.md, Deputize and links): a link goes on until an admin ends it, every admin of the thing can tell which grants are links and end any, and who lowers or revokes an actor is told which links still give more. It answers 1 and 2, and 3 as far as links go. Whom Bob let in by hand as an admin Alice finds among those with a role.

`set_role` says 2 and 3 in its documentation. `joined_by` in core/osis/src/share.rs is where a link is looked for.

## Raised
Run on two nodes: whoever has read, redeeming a link that gives write, stays at read. `grant_history` (core/engine/src/flows/grants.rs) refuses a may-grant grant where there is any, while spec/permissions.md §2.3 lets it give more, and `gives_no_more` has the redeem wait an hour for it and fail. A link giving admin does raise. Goes with item 50 of issues/spec-rewrite.md.
