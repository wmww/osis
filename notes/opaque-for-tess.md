# Opaque actors: for Tess
> Summary: What to know before changing the design or choosing between main and the branch plumb-opaque-actors: what holds, what cannot, where the faults come from, what is open, what users would notice, what still shows.

**In short**: nobody outside sees who may act as an actor, on all of osis, by tests and by hand. **It is not safe to use yet**: somebody revoked can come back as admin (Open, 1). Nearly every serious fault was in one part that main does not have: whose commit it is once an actor's keys have changed. The design: notes/actors.md; the rules: spec/actors.md.

Work is paused for changes to vision/. No fault is being chased.

## The design
- **A thing has grants, an actor has keys.** Actors are no things. Your account is a thing with an actor; others grant to the actor, which shows nothing but its public keys. The account keeps the secrets of those for the nodes with a role on it. The public is an actor whose keys everybody has.
- **Two questions, judged apart**: is this commit really that actor's, by keys; and might the actor do it, by the grants on that thing.
- Revoking a node from an account changes the actor's keys, and those of each actor below that they open.

## Where the faults come from
An attacker's list, of what the design rests on and not of slips in code:
1. **An ID can be named before anybody has seen what it names.** So "I had this" is a claim nobody can check.
2. **A statement outlives the standing of who made it.** Each kind of statement (a vouch, a list, what a change of keys tells) needs its own rule against that.
3. **Who writes a thing picks its date.** A rule that leans on one stops only honest people.
4. **When something was received only the receiver knows.** That is the one real evidence, and others have it as somebody's word. Vouches and most of the rules come from here.
5. **Replaced keys sign for ever**, and outsiders cannot tell who used them.

All of them come down to one question: when somebody is removed, what becomes of what they did before that others see only after? A design that makes this simpler helps more than any mend.

## Premises that hold
- Nobody outside sees who is behind an actor, in all that attackers searched. The last round searched little of it anew.
- A revoke needs nobody online but the revoker, also through actors below.
- Revokes made apart settle without a user, but for rare random runs that do not come to rest.

## Premises that cannot hold, by the nature of it
1. **A revoke everywhere at once.** Where an actor has not the role below that it takes, or nobody knows of what lies below, somebody who has must act there first.
2. **The same commits always reading alike.** After a change of keys an old commit counts where it had come in time, and elsewhere once somebody vouches for it.
3. **Ending a fork of an actor's keys for everybody.** Outside, keys are all there is to see. Readers stay on the side they had and are told; one new to the thing is asked.
4. **A blind store telling the sides of such a fork apart**: it serves both, each with room of its own.
5. **Telling an honest late grant from one dated back.** Who left and could let others in can still do so until an admin's node has heard of the leave and closed it.
6. **An actor's name being its own**: who holds a replaced key can, with the help of somebody who may write the thing, let a text stand as the actor's. It gives no more on the thing than the helper has.

## Open, worst first
1. **Named ahead** (critical): somebody still in signs a grant and shows nobody, vouches for it, is revoked, then shows it. It is admin again, with no fork. issues/simplify-successions.md, 1.
2. **An honest set of keys left open** (critical) to somebody revoked, beside a fork that one made up. The rule thought out for it does not always come to rest. The same issue, 2.
3. **The code and the model of the rules disagree** in at least 31 of 200,000 random worlds, 8 of them on what role a grant gives. Not traced; the merge gate fails by this one test. issues/perm-and-the-model-differ-on-a-hidden-vouch.md.
4. An actor lost with the only one who could manage it, 3 of 20,000 honest runs. issues/simplify-successions.md, 3.
5. **One node alone counting** what nobody else does: issues/kept-where-had-in-time-alone.md.
6. **What a revoked admin still has at a blind store**: issues/a-rival-of-keys-lives-on-at-a-store.md.
7. Each thing made and let go leaves some bytes for good: issues/zero-growth.md.

**Not attacked**: the last mends; most uses of the public's known keys; a store's room in a fork; two hostile together, but for vouches; who learns what, since the rules were rebuilt. **Not tried**: the app's window, LAN by hand.

**Size**: not smaller than main. The rules of keys and permissions (core/perm, core/keys) are 9,050 lines, 7,600 on main, and their three specs grew too. None of it has been cut.

## What users would notice
1. A write across things of two identities is refused: one commit has one author. Main has one write as one commit, by your rule.
2. Outsiders see a team as one. Any writer in a team may purge another's writes made as the team.
3. Nobody is granted anything by tid or pasted key alone: they must be met first, on a thing, a profile or a link.
4. Who joined by which link is not listed, and ending all joiners takes a revoke each.
5. An account is two things, the account and a home for what the person makes, and an actor.
6. Whoever reads a profile still sees its other readers, as actors.
7. An address a node gives out is longer, as it carries the node's name. One written down before does not work alone.
8. A server takes part as its node's actor, which its address names (`osis link redeem --in root`), with one grant of sync for each thing it is to keep. Never give it the account, or it sees the nodes.
9. Whoever was in a chat before a server was added cannot use that server until another member, up at the same time, has told them of the grant.
10. What was granted to a team has to be redeemed for a thing of the team's (`--in`): redeemed as oneself, nobody answers.
11. `osis-chat relay` is gone: adding a server is one grant (`osis-chat add NODE --role sync`).
12. A link that has ended reads as "nobody answered".
13. Two who use a link of one use at the same moment are both in.
14. Who reads a thing only as the public passes it on to nobody.

## What still shows
- When an actor's keys change, and that two actors' keys changed together.
- That an actor is a link or a bare node, and not an account.
- About how many actors deep a writer stands, by the size of a commit; about how many are behind an actor, coarsely, by the size of a change of its keys.
- To a reader of one thing, the tids of the others its commits wrote, as on main: so a person's home, never their account or nodes.
- How many nodes come as an actor; the network address, which can tie two identities of one node together.

## Vision
Updated in vision/abstract-model.md, vision/permissions.md and vision/crypto.md (vision/forks.md is being rewritten by Tess). Remaining implementation gaps against the updated vision: issues/path-keys.md, issues/multi-actor-commits.md, and the word actor path (issues/deprecated-terms.md).
