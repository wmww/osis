# Links
> Summary: Why a link is a thing K plus a link key L (spec/links.md): random secrets, what a redeemer trusts, ending a link and its joiners, finalization after an expiry or single use, a removed node keeping the seeds, rejected shapes.

**Principle: a link is built from what exists.** K is an ordinary thing holding the role. L is a thing minted with the key the link's seed gives, holding a role on K like any holder. A link says "add yourself with a bounded role", and no more.

## Shape
- **Several links** are several pairs of K and L.
- **To end a link but keep its joiners**, end it (`finalize_link`). To end both, remove K. **To remove one joiner**, remove it and L together: it may have kept the seed, and L's key would go on opening K's unit. The other joiners' role stays, and newcomers get a new link. Both removals are one commit with one rotation.
- **K's secrets are random.** If they came from the seed, every holder of a read link would have K's admin secret, and with it the power to write and delete at every blind store of K. And a rotation of K by a writer would strand L, who could be boxed nothing. So L has a key of its own, at 1.2 KB per box.
- **L holds its role with may-grant, and the sharer stays K's only admin.** May-grant only adds holders that have no grant yet, so a link holder can remove and lower nobody. Rejected: L as an admin of K, with which any holder could remove other joiners.
- **An `until`, not an expiring commit**: an expiry would purge the certificates that joiners' writes rest on.
- **Acting as L is for reading only.** Everyone with the link shares L's identity, so their writes would collide.
- **No link at sync**: to redeem, one reads K's unit as L. Storage for someone is a sync grant to their account, which also names who holds it.
- Joiners see each other on K's roster.

## Redeeming
- **A link outlives K's rotations**, as L is a holder like any and each rotation boxes it. Rejected: sealing to L anew after each rotation (a commit more each time); not rotating K when a joiner leaves (a removal rotates it anyway). So someone who left and kept the link's text can join again.
- **It fails only on evidence**: a history this node holds that ended L. A peer's refusal decides nothing, and an L not seen yet may still be on its way. So `Invalid` needs a complete pass of K's unit; a node cut off halfway hears `Network`, since an app reads `Invalid` as a dead link.
- **The target is only the text's word.** Nothing signs it. So a redeemer joins only once K's grant on that target is here. Not covered: K's admin can give K roles on anything else, and a joiner then holds that too.
- **A joiner leaves K once K is off the target.** Else each joiner would sync K and dial its sharer for ever. The target believed is the one in K's creation record, which only K's creator wrote.
  - Rejected: any thing K was put on. Anyone can put K on a thing of theirs and take it off again, pushing every joiner out.

## Finalization
Everyone with the link signs as L, so nobody's list bounds the times L claims. After `until`, a holder can sign a join backdated before it. After a single use, a second holder can sign an earlier one. So expiry and single use bind only honest clients, until one of the sharer's nodes writes a real removal of L.
- **Whom it removes**: everyone who may add actors to K, not L alone (`Engine::link_adders`). May-grant can be handed on, so a holder of the link can leave a key of its own on K, and ending L only would leave the link open with nobody listing it. A person a link holder granted the flag before they joined goes too, and needs a new link.
- **Who**: any node holding the seed and admin on K, after a complete pass of K begun once it judged the link due. So its list covers the honest joins that reached K's sources.
- **When**: L is past `until`, or its last write is no explicit removal. A joiner may renew L by a grant, which must not keep the link alive.
- The seed's thing is released in the same transaction. Writing the removal twice does no harm.
- **What stays open** (Tess: keep): while all the sharer's nodes are offline after `until`, a backdated join is received by that pass and stands. Cutting it would cut honest late ones too, which look the same.
- **A lost race may flip**: two redeem a single-use link at once, and the sharer's list may drop the one that looked like the winner. The loser has dropped what it held and reads again once the finalization reaches it, at the cost of fetching again.

## A removed node keeps the seeds
It read them as a node of the account, so it opens each K until that link is ended. Removing a node does not end the links, since a shared link dying because a phone was replaced would surprise people. `remove_node` returns the links that still work, and the caller decides. A link made on the removed node and never synced is unknown here.
