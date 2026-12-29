# Opaque actors: for Tess
> Summary: What to know before choosing between main and the branch plumb-opaque-actors: what the design is, which premises hold, which cannot, what is open, what users would notice, what still shows.

**In short**: nobody outside sees who may act as an actor, on all of osis, by tests and by hand. It costs a part of the rules that main does not have, about whose commit it is once keys have changed, and that part is where nearly every hole of the build was. The design: notes/actors.md; the rules: spec/actors.md.

**State**: the merge gate passes on ed852c61e7, 2,247 tests with 78 ignored; after it only texts changed. Core's source is as long as main's. Not tried: LAN by hand, the app's window, and a fresh attack on the last rule of all (a change of keys names the change it follows, by its ID).

## The design
- **A thing has grants, an actor has keys.** Your account is a thing; its actor is another, that shows nothing but its public keys. Others grant to the actor. The account keeps the secrets of its keys for the nodes with a role on it.
- **Two questions, judged apart**: is this commit really that actor's, by keys; and might the actor do it, by the grants on that thing, by main's rules of lists, vouches and forks.
- Revoking a node from an account changes the actor's keys, and those of each actor below that they open.

It is your outline (keys give the ability to act as an actor, those with a role keep the tree below, nobody syncs upward), but for two things: an actor's keys are not written on every thing it has a role on, and each commit is also signed by who made it, seen only one step in.

## Premises that hold
- Nobody outside sees who is behind an actor. Two attackers searched all that an outsider, a contact and a blind store hold or are sent.
- One revoked acts no more and opens nothing new, with only the revoker up, also through actors below, also with a friend still in at read or write.
- Honest work stays through changes of keys, through blind stores and for nodes long away.
- Revokes made apart settle without a user.
- A party's own date takes from others no more than the party could undo in the open: with that one principle the worst holes closed.

## Premises that cannot hold, by the nature of it
1. **A revoke everywhere at once.** Where an actor has not the role below that it takes, or nobody knows of what lies below, somebody who has must act there first.
2. **The same commits always reading alike.** After a change of keys an old commit counts where it had come in time, and elsewhere once somebody vouches for it.
3. **Ending a fork of an actor's keys for everybody.** Outside, keys are all there is to see. Who was once admin can always make a rival set. Readers stay on the side they had and are told; one new to the thing is asked.
4. **A blind store telling the sides of such a fork apart**: it serves both, for as long as it stands.

## Open, worst first
1. **Dates of leaves** (critical; main's rules say the same, but the attack was run here alone). Who left a thing as admin, or holds a link's text, can sign a leave or revoke with an old date and so throw out those they had let in: issues/who-left-revokes-dated-before-its-leave.md, issues/what-a-links-text-still-takes.md.
2. **A store's room** during a fork of keys can be filled by the hostile side: issues/a-rival-of-keys-lives-on-at-a-store.md, with four choices.
3. **Who joins after a founder was revoked** can be led by that founder's word: issues/a-revoked-founder-speaks-to-who-comes-after.md.
4. **One node alone counting** what nobody else does, with no fork shown, in about 2 of 1,000 random honest runs: issues/kept-where-had-in-time-alone.md.
5. **Actors with roles on each other in a ring** may take long to come to rest, or in rare runs do not.
6. **A reader's new keys** make everybody vouch again; the cure is known: issues/readers-keys-cost-words.md.
7. **Keys replaced apart** by honest people do not always come together again where one join missed another change, and a node may then replace keys without end: issues/a-join-not-gone-by-leaves-a-set-behind.md.
8. Each thing made and let go leaves about 170 bytes for good in a home, 42 before: issues/zero-growth.md.
9. One test of sync ran a quarter of an hour once in the night and never again. The cause is not known.

## What users would notice
1. A write across things of two identities is refused: one commit has one author. Main has one write as one commit, by your rule.
2. Outsiders see a team as one. Any writer in a team may purge another's writes made as the team.
3. Nobody is granted anything by tid or pasted key alone: they must be met first, on a thing, a profile or a link.
4. Who joined by which link is not listed, and ending all joiners takes a revoke each.
5. An account is three things: the account, its actor, and a home for what the person makes.
6. Whoever reads a profile still sees its other readers, as actors.
7. An address a node gives out is longer, as it carries the node's name. One written down before does not work alone.
8. A server takes part as its node's actor, which its address names (`osis link redeem --in root`), with one grant of sync for each thing it is to keep. Never give it the account, or it sees the nodes.
9. Whoever was in a chat before a server was added cannot use that server until another member, up at the same time, has told them of the grant.
10. What was granted to a team has to be redeemed for a thing of the team's (`--in`): redeemed as oneself, nobody answers.
11. `osis-chat relay` is gone: adding a server is one grant (`osis-chat add NODE --role sync`).
12. A link that has ended reads as "nobody answered".

## What still shows
- When an actor's keys change, and that two actors' keys changed together.
- That an actor is a link or a bare node, and not an account.
- About how many actors deep a writer stands, by the size of a commit; about how many are behind an actor, coarsely, by the size of a change of its keys.
- To a reader of one thing, the tids of the others its commits wrote, as on main: so a person's home, never their account or nodes.
- How many nodes come as an actor; the network address, which can tie two identities of one node together.
- To whoever serves a public thing, the actor that reads it.

## Vision
What of vision/ would change: issues/vision-and-opaque-actors.md.
