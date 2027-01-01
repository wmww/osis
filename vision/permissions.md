# Permissions

## Grants
Each thing contains a set of grants of roles to actors. Roles can be granted, revoked, raised or lowered. Grants are unilateral by the granted-on thing, no role is needed on the actor being granted to. Syncing an actor or actor owning thing gives no way to enumerate all things it has roles on.

## Mint admin
When a thing is first minted, it contains a single admin known as its mint admin. In some cases, optimizations may take advantage of the mint-admin-only case being common and treat things which have had no roles changed specially under the hood. From the API's point of view, however, the mint admin is a totally normal admin which can be lowered/revoked like any other. Once other grants are made, the mint admin should generally be treated the same as any other by the implementation as well to avoid extra states.

## Privacy
≥sync on a thing reveals grants on that thing, but not which things their actors are owned by. An actor's type and current public keys are syncable by anyone with the immutable actor ID, so anyone who has come into contact with an actor in any way can forever sync the full history of which keys rotated and when. Because owned actors are generally coupled 1:1 with an owning thing for the lifetime of that thing, someone who previously had ≥read on an owning thing can still connect it to its actor and see the actor's key rotations.

## Revocation
Grants can be revoked, and once revoked an actor has essentially no rights beyond what it would have if it had no permissions in the first place. A revoked actor may still have a role along some indirect path. We do not attempt to prevent a user from altering their node software to persist data that would normally be deleted on revoke. Writes of a revoked actor known to have been made before the revoke remain valid, while other writes from it are dropped to prevent a revoked writer from backdating new writes (see vouches for details).

### Indirect revocation
Immediate indirect revocation is best-effort. Revocation is only effective once the keys of the relevant actors have rotated, and those rotations may take time to cascade through the network if the initial revoking node does not sync the things or have the permissions needed.

### Vouches
When an actor's role on a thing is revoked/lowered, or the actor's admin/write keys rotate, newly received old commits from that actor become indistinguishable from backdated commits. Revoking should not wipe past commits from revoked actors, nodes should converge, and new nodes should accept old commits from now-revoked actors, so the vouching mechanism keeps commits after their author has been revoked/lowered.

Any node with an actor that continues to have the role necessary to create the original commit can vouch for a commit. Vouches are themselves commits, and sync to other nodes. When lowering/revoking/rotating keys the node doing this immediately makes whatever relevant vouches it is allowed to. Other nodes automatically vouch as needed. To decide if a commit is eligible to be vouched for, nodes judge the time of the action that triggered the vouch (eg an actor key succession, earlier of claimed time or received time) against the time of receiving the commit (ignoring claimed time). Nodes may also vouch for commits made/received after a succession if they have access to actor path elements that show the commit was authored by a node that still has the required role. Vouches only last as long as the voucher has the required role, and after that must themselves be vouched for to remain valid.
