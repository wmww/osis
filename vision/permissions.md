# Permissions

## Grants
Each thing, logically, contains a set of grants of roles actors have on the thing. Roles can be granted, revoked, raised or lowered, and these change the grant set. Grants are unilateral by the granted-on thing. Roles can only be granted to actors, but once a thing has been made an actor roles may be granted to it on things without the actor's involvement or knowledge. Syncing an actor gives no way to enumerate what things it has roles on as this is not actor data.

## Mint admin
When a thing is first minted, it contains a single admin known as its mint admin. In some cases, optimizations may take advantage of the mint-admin-only case being common and treat things which have had no roles changed specially under the hood. From the API's POV however, the mint admin is a totally normal admin which can be lowered/revoked like any other. Once other grants are made, the mint admin should generally be treated the same as any other by the implementation as well, to avoid extra states.

## Indirect grants
Actors may hold roles indirectly. Actors hold the minimum role of the path that connects them to the end thing.

## Privacy
If X holds a role on Y and Y holds a role on Z, syncers of Z may need the X -> Y grant to judge X's writes on Z via Y despite not syncing Y. Granting is unilateral by the granted-on thing, therefore grants on actors are essentially public, syncable by anyone who knows the actor's tid (including grants made before a thing became an actor). Grants on non-actor things are visible to everyone with a role on the thing (including sync).

## Permissions unit
Thing actors have a second sync unit, known as the permissions unit. It's unencrypted, and can be synced by anyone with the actor's tid. It holds all the grants/revokes/raises/lowers needed to know what actors have what roles on the actor thing, as well as its public sealing keys. Nodes sync the permissions unit of every actor which has or had a role on something they sync, recursively. The permissions unit does NOT carry any info on what things the actor has roles *on*.

## Revocation
Grants can be revoked, and once revoked an actor has essentially no rights beyond what it would have if it had no permissions in the first place. An actor revoked along one path may still have a role via a different path, and we do not attempt to prevent a user from altering their node software to persist data that would normally be deleted on revoke. Writes of a revoked actor the revoker had synced remain valid. Writes remaining writers had synced before the timestamp of the revoke also remain valid. Other writes are dropped to prevent a revoked writer from backdating new writes.
