# Links
> Summary: Why a link is an actor granted on the target (spec/links.md): what a redeemer trusts, ending a link and its joiners, what the sharer revokes after an end date or a single use, a revoked node that keeps the seeds, and what changes with the rebuild.

**Principle: a link is built from what exists.** L is an actor whose keys come of the link's secret, granted on the target like any. A link says "add yourself with a bounded role", and no more.

To come (issues/design-pass.md, Deputize and links): ending a link is an act of its own, which any admin of the thing can do; lowering a joiner ends no link, and the admin who does it is told of the links that still give more.

## Shape
- **L may let others in, and nothing else** (may-grant). Without that the joiners would share one identity, or could put each other out.
- **A joiner has a grant of its own on the target**, so it needs nothing of the link once it is in. Who came by which link is told by the role commits, and not listed.
- **Acting as L is for reading and joining only.** Everyone with the link shares L's keys, so their writes would collide.
- **The end date is plain data**, in the link's text and with its seed: the redeemer needs it before it has anything else, the sharer's nodes to know when to end the link. A joiner who is in stays in, and a link to last longer is a new one.
- **To end a link and keep its joiners**: `Engine::end_link`. Today, **to take a role from a joiner** also revokes L in the same commit (`Engine::lower_joiner`), as they may have kept the seed; a lowering that leaves what the link gives ends nothing. The other joiners stay, and newcomers get a new link.
- **No link at sync**: storage for someone is a grant of sync to the node that is to keep it (notes/accounts.md, A server).

## Redeeming
- **A link outlives the target's rotations**, as L is an actor like any. So someone who left and kept the link's text can join again.
- **It fails only on evidence**: a history this node holds that ended L. A peer's refusal decides nothing, and an L not seen yet may still be on its way. A node cut off halfway hears `Network`, since an app reads `Invalid` as a dead link.
- **The target is only the text's word.** Nothing signs it. So a redeemer joins only once L's grant on that target is here.

## What the sharer revokes
Everyone with the link signs as L, so nobody's list bounds the times L claims: after the end date, or a single use, whoever holds it can sign an earlier join. So both bind only honest clients, until one of the sharer's nodes writes a real revoke of L.
- **Whom it revokes**: L and everyone whose power to let others in goes back to L (`Engine::link_adders`), as that power can be handed on.
- **Who**: any node holding the seed and admin on the target, after a complete pass of the target begun once it judged the link due. So its list covers the honest joins that reached the target's sources.
- **When**: the end date has come by the node's clock, or L left (single use).
- Two nodes of the sharer may each write it. Where one had received a join the other had not, the joiner is out at every node, and redeems a new link.
- **What stays open** (Tess: keep): while all the sharer's nodes are offline after the end date, a backdated join is received by that pass and stands. Cutting it would cut honest late ones too, which look the same.
- **Two who redeem a single-use link at once are both in**, until the sharer's revoke: it drops a join it had not received.

## A revoked node keeps the seeds
It read them as a node of the account, so it can join each target until that link is ended. Revoking a node does not end the links, since a shared link dying because a phone was replaced would surprise people. `revoke_node` returns the links that still work, and the caller decides. A link made on the revoked node and never synced is unknown here.
