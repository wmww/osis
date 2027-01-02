# A link and a role somebody has already
> Summary: Somebody made a reader can come back as a writer by a link, where the admin who did it does not have that link, or where they made one themselves as an admin. A link giving more than somebody has is not joined. And whether lowering one joiner should end a link others were given.
> Priority: normal
> Tags: osis, engine, security, tess-call

## For Tess
Bob joined by a link that lets people write. Alice makes him a reader. He may still have the link, and could leave and join by it again, as a writer.
1. **Now the link stops working for everybody** when Alice does that (or removes him). Those who joined by it stay. Anyone who was sent the link and has not used it yet needs a new one, and neither they nor Alice are told. The other way: the link goes on, Alice is told that Bob may still have it, and she decides. Is stopping it right for a link on a poster, too?
2. **If Alice did not make the link, it goes on and Bob can come back** (run on three nodes, lowered and removed). Only the devices of whoever made a link know that it is one. To Alice it looks like a person who may add others. Should all admins of a thing see which links lead to it? Then any of them could stop one.
3. **If Bob was an admin and made a link himself, he can come back by that as an admin** (run). He could as well have added a friend. Alice can find both among those with a role, if she looks. Should she be shown, when she lowers an admin, whom he let in?

`set_role` says 2 and 3 in its documentation. `joined_by` in core/osis/src/share.rs is where a link is looked for.

## Raised
Run on two nodes: whoever has read, redeeming a link that gives write, stays at read. `grant_history` (core/engine/src/flows/grants.rs) refuses a may-grant grant where there is any, while spec/permissions.md §2.3 lets it give more, and `gives_no_more` has the redeem wait an hour for it and fail. A link giving admin does raise. Goes with item 50 of issues/spec-rewrite.md.
