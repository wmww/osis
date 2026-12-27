# Links
> Summary: Why a link is a thing K plus a key actor L (spec/links.md): what a redeemer trusts, ending a link and its joiners, the sharer's revoke after an end date or single use, a revoked node keeping the seeds, rejected shapes.

**Principle: a link is built from what exists.** K is an ordinary actor holding the role. L is a key actor whose seed is the link's secret, holding a role on K like any. A link says "add yourself with a bounded role", and no more.

## Shape
- **Several links** are several pairs of K and L.
- **To end a link but keep its joiners**, end it (`Engine::end_link`). To end both, revoke K. **To revoke one joiner**, revoke it and L together: it may have kept the seed, and L would go on opening K. The other joiners' role stays, and newcomers get a new link. Both revokes are one commit with one rotation.
- **L is an actor of its own**, so it is revoked, sealed and limited like any. Were K's key made from the seed, whoever has the text would open every later key of K.
- **L holds its role with may-grant, and the sharer stays K's only admin.** May-grant only adds actors that have no grant yet, so whoever holds the link can revoke and lower nobody. Rejected: L as an admin of K, with which anyone holding the link could revoke other joiners.
- **The end date is plain data**, in the link's text and with its seed: the redeemer needs it before it has anything else, the sharer's nodes to know when to end the link. No grant carries it. A joiner who is in stays in, and a link to last longer is a new one.
- **Acting as L is for reading only.** Everyone with the link shares L's identity, so their writes would collide.
- **No link at sync**: to redeem, one reads K's unit as L. Storage for someone is a sync grant to their account, which also names who holds it.
- Joiners see each other on K's grants.

## Redeeming
- **A link outlives K's rotations**, as L is an actor like any and each rotation seals to it. Rejected: sealing to L anew after each rotation (a commit more each time); not rotating K when a joiner leaves (a revoke rotates it anyway). So someone who left and kept the link's text can join again.
- **It fails only on evidence**: a history this node holds that ended L. A peer's refusal decides nothing, and an L not seen yet may still be on its way. So `Invalid` needs held role commits that show the end, or a peer's word of it with its evidence; a node cut off halfway hears `Network`, since an app reads `Invalid` as a dead link.
- **The target is only the text's word.** Nothing signs it. So a redeemer joins only once K's grant on that target is here. Not covered: K's admin can give K roles on anything else, and a joiner then holds that too.
- **A joiner leaves K once K is off the target.** Else each joiner would sync K and dial its sharer for ever. The target believed is the one in K's creation record, which only K's creator wrote.
  - Rejected: any thing K was put on. Anyone can put K on a thing of theirs and take it off again, pushing every joiner out.

## The sharer's revoke
Everyone with the link signs as L, so nobody's list bounds the times L claims. After the end date, whoever holds it can sign a join backdated before it. After a single use, a second one can sign an earlier one. So the end date and single use bind only honest clients, until one of the sharer's nodes writes a real revoke of L.
- **Whom it revokes**: everyone who may add actors to K, not L alone (`Engine::link_adders`). May-grant can be handed on, so whoever holds the link can leave a key of its own on K, and ending L only would leave the link open with nobody listing it. A person granted the flag by whoever held the link before they joined goes too, and needs a new link.
- **Who**: any node holding the seed and admin on K, after a complete pass of K begun once it judged the link due. So its list covers the honest joins that reached K's sources.
- **When**: the end date has come by the node's clock, or L left (single use). Granting L again after its leave does not keep the link alive: only an explicit revoke answers a leave.
- Two nodes of the sharer may each write it. Where one had received a join the other had not, the later end's list decides: it does not name the join, so the joiner is out at every node, and redeems a new link.
- **What stays open** (Tess: keep): while all the sharer's nodes are offline after the end date, a backdated join is received by that pass and stands. Cutting it would cut honest late ones too, which look the same.
- **A lost race may flip**: two redeem a single-use link at once, and the sharer's list may drop the one that looked like the winner. The loser has dropped what it held and reads again once the removal reaches it, at the cost of fetching again.

## A revoked node keeps the seeds
It read them as a node of the account, so it opens each K until that link is ended. Revoking a node does not end the links, since a shared link dying because a phone was replaced would surprise people. `remove_node` returns the links that still work, and the caller decides. A link made on the revoked node and never synced is unknown here.
