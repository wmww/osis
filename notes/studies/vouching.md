# Vouching for what a revoked admin did
> Summary: Study: what is proved and what was run of the rule that what a revoked admin did falls, but for what the revoke's list or another admin's vouch names; the cases that stay wrong under any such rule, and the rules turned down.

For grants and revokes on one thing, with no change of keys. Built on notes/studies/what-stands.md. **Proved** = argued below. **Modelled** = run in roles-model as it was at 58f538fc01. **Argued** = neither. The whole study, with its stories and how a party gives way in a fork: `vouching.md` in notes/studies at `c0b144735b`.

## The rule
**What a revoked admin did and vouched for falls, but for what the revoke's list or another admin's vouch names.**
- A list and a **vouch** are the same thing: a **word** that this revoke does not strike these acts. A list is the revoker's, written at once. A vouch is any admin's of the act's thing, written later, for acts on that thing.
- **A word falls to a later revoke of its writer that does not name the act it is for.** So a revoke names also what the lists and vouches it names keep, as far as its writer had it.
- **In a loop that trust does not settle, a revoke falls if it cannot stand, whether read as standing or as fallen.** So a party of a fork can give way by a leave dated just before its revoke: no side can hold that revoke then.
- **A node vouches unasked** when a revoke strikes an act that it had received before the revoke, by the revoke's `ts` and before it heard of it, and that would stand with its word. It leaves out what fell in its own reading, and what takes the revoke's own ground: that is a fork, for people to settle.

## Why it holds
**Proved** for a node with no side. Let X be a reading of everything but H with nothing open, where each verdict has its reason, and let every act of H fall by X. Settling with H can only leave acts undecided, or agree with X:
- Reasons draw only what holds in every consistent reading, and X is one. Words add nothing to this: more words standing only strike less.
- The clause for loops lets a revoke fall only where reading it as standing is inconsistent. So it does not stand in X either.

**Vouches cannot hold each other up.** A vouch is dated after the revoke it is on, and an act needs a standing ground. Two revoked friends would each have to vouch after their own revoke (modelled, all dates).

**Modelled**, with none failing: every small world of admins, lists, leaves and vouches (3 people and 5 acts, 1.5 million worlds; 4 and 4, 160,000); a million random worlds with made-up acts between honest batches; 30,000 worlds of honest admins who write by the rule, after which the revoked ones make things up, for three rounds. Each control fails: a list that keeps for good what it names, a vouch that outlives its writer, no vouching at all.

## Cases that stay wrong
- **What no other admin had falls**, and so does what only those had whose own role rests on it. No rule can tell it from an act made up later (proved: the two worlds hold the same commits). What is wanted again is done again.
- **Two let in by the revoked one cannot vouch for each other.** Bob let Carol and Dave into D, and only they sync it: both fall. The same worlds as above.
- **What cannot stand beside the revoke that took it, or beside its voucher's own role, falls** though an admin had it: Bob had revoked Alice, whose revoke of him it is.
- **A vouch for a revoke may hang on its own list.** Carol revoked Alice, who had let Dave in, and her list names his grant. Erin revokes Carol without having heard of that. Dave cannot vouch for Carol's revoke: his own role would rest on a list that he himself keeps up. Somebody else has to.
- **After a user's choice in a loop**, which nothing signed supports, a made-up act can still move a later reading: 3 of 200,000 worlds with choices.
- **A made-up act can open a fork also at a node that held a side**, where a vouch names a revoke and not all that its list keeps: 11 of the 1.5 million worlds. It is shown, and moves nothing.
- **A vouch opens a fork that an admin had ended.** Bob and Erin revoked each other, and Alice revokes Bob, which ends it everywhere. Carol's node had heard Bob's revoke of Erin alone, and vouches for it unasked: a node with no side is asked again (modelled). A list's silence reads as "had not heard", also where it means "this goes". So keeping what anybody had, and ending a fork by revoking a party, do not go together.
- **Leaving out does not undo.** Erin revokes Carol and leaves out what Carol had just done; any other node that had it vouches for it (modelled). What she wants gone she undoes by name.
- **A friend in good standing** vouches for a revoke of Alice that Bob, out, dates back. Alice is out at every node with all she did since that date. Carol could do so by a revoke of her own, but that one goes with Carol. After this one a fork between Alice and Bob stays until Bob is revoked once more (modelled).
- **One honest fork of two vouches**: Carol's node had Bob's revoke of Erin alone, and Erin's node his revoke of Carol alone. Somebody chooses.
- **A list that names what had fallen** lets a revoked admin's later vouch for it count. A writer leaves such out, and no reader can check it.

**For content less is asked**: a list names every commit ever received, and each later revoke would have to name them again. The price: Carol's list or vouch may name a text of Bob's that nobody else ever had, and it counts when it comes out. It is one commit fixed before she was revoked, not a door. But a purge request held back so would destroy a whole aspect when it comes out (modelled), so those go with the grants.

**Unsent writes of one who was let in by the revoked party**: nobody revoked them, their grant only lost its ground. The study advised to keep such writes, hidden, until their writer discards them or is let in again (issues/unsent-writes-of-one-put-back.md).

## Turned down
| rule | smallest counterexample |
|---|---|
| A list keeps for good what it names | Bob makes Mallory admin and shows it to Carol alone. Carol revokes him, naming it. Alice revokes Carol, naming her revoke. Then the grant comes out, and counts |
| A vouch counts once made | Erin, revoked, dates one back for Bob's made-up grant |
| A vouch may be dated before the revoke it is on | Erin had left. She dates a vouch to when she was admin, against a later revoke |
| Any writer vouches for a grant | a writer and a revoked admin together let anybody in |
| A vouch speaks for a commit's acts on every thing | Erin, admin of D alone, keeps Bob's grant on Org |
| Leaving takes one's revokes back | Bob revoked Carol for good reason and left a year later. Carol dates a revoke of Bob back, and is in |
| An act that takes back one's own revoke, and strikes wherever it has ground | Bob revoked Carol, Alice then Bob. Bob dates one back, and Carol a revoke of Alice: Alice is out, unshown |
| The clause for loops is asked before trust | in a loop of three a user chose a side. One it left out gives way, and the choice turns round, unshown |
| The clause reads the revoke as standing only | a revoke falls though nothing that stands strikes it, and later readings move |
| Vouches are trusted as revokes are | readings move at once under what stood (random search) |
