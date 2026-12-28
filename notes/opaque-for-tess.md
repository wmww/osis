# Opaque actors: for Tess
> Summary: What to know before choosing between main and this branch: which premises hold and which cannot, what users would notice, what works on the branch. Kept current while it is built; deleted once read.

## Premises
**Holds**, in running code, by tests over whole nodes and by hand:
- Nobody outside sees who is behind an actor: all that an outsider, a contact and a blind store hold or are sent was searched.
- A revoked node acts no more and opens nothing new, with only the revoker up, two actors deep, and with two who pool their keys.
- Honest work stays through changes of keys, by blind stores and for nodes long away. Revokes made apart settle with no user.
- Main's rules of what stands, lists, vouches and forks carry over, among actors on one thing.

**Open and critical**: one who was once admin can change the keys of their own actor, dated back, and take a thing from everybody they had let in (issues/a-succession-dated-back-takes-what-its-author-granted.md). The rule against it is being modelled.

**Cannot be had, by the nature of the design**
- A revoke at once where the actor has not the role below that it takes, or where the revoker does not know of what lies below.
- The same commits always reading alike: a commit signed with a replaced key counts where it came in time, and elsewhere once somebody speaks for it.

## What users would notice
1. A write across things of two identities is refused: one commit has one author. Main has one write as one commit, by Tess's rule.
2. Outsiders see a team as one. Any writer in a team may purge another's writes made as the team.
3. Nobody is granted anything by tid or pasted key alone: they must be met first, on a thing, a profile or a link.
4. Who joined by which link is not listed, and ending all joiners takes a revoke each.
5. An account is three things: the account, its actor, and a home for what the person makes.
6. Whoever reads a profile still sees its other readers, as actors.
7. An address a node gives out is longer, as it carries the node's name. One written down before does not work alone.
8. A server takes part as its node root, which its address names (`osis link redeem --in node`), with one grant of sync for each thing it is to keep. Given a role by its account, it is not found by its address. Never give it the account, or it sees the nodes.
9. Whoever was in a chat before a server was added cannot use that server until another member, up at the same time, has told them of the grant.
10. What was granted to a group has to be redeemed for a thing of the group's (`--in`): redeemed as oneself, nobody answers. Making a thing for a group takes that too.
11. `osis-chat relay` is gone: adding a server is one grant (`osis-chat add NODE --role sync`), as a link needs none of its own.
12. A link that has ended reads as "nobody answered" (issues/ended-link-reads-as-nobody-answered.md).

## Walked by hand
With real processes on one machine, over QUIC: pairing, a thing shared between accounts, a chat of three by a link, a server that reads nothing between two never up together, a node revoked with the others down, a member revoked, two admins and two nodes revoking each other apart, a group writing as one. All work, but that one who gives way in a fork tells nobody else yet, and `osis sync` without a thing does not end on a node that joined something.

## What still shows
- When an actor's keys change, and that two actors' keys changed together.
- About how many actors deep a writer stands, by the size of a commit.
- To a reader of one thing, the tids of the others its commits wrote, as on main: so a person's home, never their account or nodes.
- About how many are behind an actor, coarsely, by the size of a change of its keys.
- How many nodes come as an actor; the network address, which can tie two identities of one node together.
