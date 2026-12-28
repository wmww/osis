# Links
> Summary: Why a link is a thing K plus a key actor L (spec/links.md): what a redeemer trusts, ending a link and its joiners, the sharer's revoke after an end date or single use, a revoked node keeping the seeds, rejected shapes.

**Principle: a link is built from what exists.** K is an ordinary actor holding the role. L is a key actor whose seed is the link's secret, holding a role on K like any. A link says "add yourself with a bounded role", and no more.

## Shape
- **To end a link but keep its joiners**, end it (`Engine::end_link`). To end both, revoke K. **To revoke one joiner**, revoke it and L together, in one commit with one rotation: it may have kept the seed, and L would go on opening K. The other joiners' role stays, and newcomers get a new link.
- **L is an actor of its own**, so it is revoked, sealed and limited like any. Were K's key made from the seed, whoever has the text would open every later key of K.
- **L holds its role with may-grant, and the sharer stays K's only admin.** May-grant only adds actors that have no grant yet, so whoever holds the link can revoke and lower nobody.
- **The end date is plain data**, in the link's text and with its seed: the redeemer needs it before it has anything else, the sharer's nodes to know when to end the link. A joiner who is in stays in, and a link to last longer is a new one.
- **Acting as L is for reading only.** Everyone with the link shares L's identity, so their writes would collide.
- **No link at sync**: to redeem, one reads K's unit as L. Storage for someone is a sync grant to their account.

## Redeeming
- **A link outlives K's rotations**, as L is an actor like any. So someone who left and kept the link's text can join again.
- **It fails only on evidence**: a history this node holds that ended L. A peer's refusal decides nothing, and an L not seen yet may still be on its way. A node cut off halfway hears `Network`, since an app reads `Invalid` as a dead link.
- **The target is only the text's word.** Nothing signs it. So a redeemer joins only once K's grant on that target is here. Not covered: K's admin can give K roles on anything else, and a joiner then holds that too.
- **A joiner leaves K once K is off the target**, or each would sync K and dial its sharer for ever. The target believed is the one in K's creation record. Rejected: any thing K was put on, as anyone can put K on a thing of theirs and take it off again, pushing every joiner out.

## The sharer's revoke
Everyone with the link signs as L, so nobody's list bounds the times L claims: after the end date, or a single use, whoever holds it can sign an earlier join. So both bind only honest clients, until one of the sharer's nodes writes a real revoke of L.
- **Whom it revokes**: everyone who may add actors to K, not L alone (`Engine::link_adders`). May-grant can be handed on, so whoever holds the link can leave a key of its own on K.
- **Who**: any node holding the seed and admin on K, after a complete pass of K begun once it judged the link due. So its list covers the honest joins that reached K's sources.
- **When**: the end date has come by the node's clock, or L left (single use).
- Two nodes of the sharer may each write it. Where one had received a join the other had not, the joiner is out at every node, and redeems a new link.
- **What stays open** (Tess: keep): while all the sharer's nodes are offline after the end date, a backdated join is received by that pass and stands. Cutting it would cut honest late ones too, which look the same.
- **A lost race may flip**: two redeem a single-use link at once, and the sharer's list may drop the one that looked like the winner.

## A revoked node keeps the seeds
It read them as a node of the account, so it opens each K until that link is ended. Revoking a node does not end the links, since a shared link dying because a phone was replaced would surprise people. `revoke_node` returns the links that still work, and the caller decides. A link made on the revoked node and never synced is unknown here.
