# Vouching for a revoked admin's acts, and taking one's own revoke back
> Summary: Study, not a design: an admin adds what they had received to a revoke's list, and the revoke's own writer may take it back. The first makes one sentence of content and roles, and takes out more than it brings. The second is one act and one clause for loops. What each costs, the stories, the cases that stay wrong, and what a making that nobody vouches for should mean.

Built on the rule of spec/validity.md §1.4-§1.5, as if grants had no `until` (issues/drop-expiring-grants.md). **Proved** = argued below. **Modelled** = run in roles-model `paths/vouch.rs`. **Argued** = neither.

## The rule
1. **What a revoked admin did and vouched for falls, but for what the revoke's list or another admin's vouch names.**
2. **An admin may take back a revoke of their own. It then counts no more.**

Both are acts on an earlier revoke, need admin, are dated after it, and stand or fall as any act does. In the words of the spec:
- A revoke's list and a **vouch** are the same thing: a **word** that this revoke does not strike these acts. A list is the revoker's, written at once. A vouch is any admin's of the act's thing, written later, for acts on that thing.
- **A word falls to a later revoke of its writer that does not name the act it is for.** So a revoke names also what the lists and vouches it names keep, as far as its writer had it.
- A **withdrawal** strikes one revoke, made by the same writer. Nobody else's revoke of the same person is touched.
- **In a loop that trust does not settle, a withdrawn revoke falls if it cannot stand, whether read as standing or as fallen.** This is the one clause added to §1.5. Without it a pair stays a fork, since the withdrawal falls with its writer.

**What they share** is less than hoped: both speak about an earlier revoke and need nothing new to stand or fall. But a vouch gives and a withdrawal takes. Read as "a vouch for everything", a withdrawal settles no pair by reasons (argued), so they stay two.

## Who writes what, and when
- **A node vouches unasked** when a revoke strikes an act that it had received before the revoke, by the revoke's `ts` and before it heard of it, and that would stand with its word. One commit per thing, for all such acts and revokes at once. What another admin's standing vouch keeps already needs no second. So each admin writes at most one per revoke and thing, and one more if a vouch falls (modelled).
- **It leaves out** what fell in its own reading, and what takes the revoke's own ground: that is a fork, for people to settle (as §1.8 for a list). If its own role was taken by what it had, it vouches for no revoke at all, or two honest nodes could open a fork.
- **By hand**: an admin may vouch for acts received later. That is a restore, never automatic.
- **A withdrawal** is always a user's.

## Taking back with no new act
The clause for loops need not speak of withdrawals: **in a loop that trust does not settle, a revoke falls if it cannot stand, whether read as standing or as fallen.** The proof below uses nothing else of a withdrawal. An ordinary leave then does for one: Bob dates it to just before his revoke of Carol, on the grant that her revoke takes. It strikes his revoke, and hers strikes it, so no side holds his. The fork is over at every node, whatever it trusted, and what he did before stays (modelled: pairs, rings of 2 to 6, across two things, and without vouches, as an addition to the rule of spec/validity.md alone).
- A leave of today's date ends nothing, so one who revoked Carol for good reason and left a year later gives her nothing.
- One who dates such a leave back once a third revoked them gains nothing, alone or with Carol, but a fork at a node with no side.
- It asks one thing of writers: this leave is stamped before what they hold (spec/crdt.md §2.2 Next stamp). Receivers take any date already.
- What it does not do: take back a revoke and stay in. A new grant lets Carol in again, without what she did meanwhile. A withdrawal outside a fork gives that back too: had she revoked Alice while out, Alice is out at every node, unasked, with all she did since (modelled).
- A new grant to Carol and a leave of today do not end a fork: the sides still read apart what she did meanwhile (modelled).

The searches of Why it holds pass with the general clause (`How::any`): every world of 3 people and 4 acts and of 4 and 4, 200,000 random worlds, 3,000 of honest admins.

## Stories
**Dave.** Alice revokes Bob from Org. She does not sync D, where Bob had let Dave in, and Carol does.
- Dave is out from when his node hears of the revoke until one admin of D who had the grant has been online. If Carol is away for a week, that is a week. Then he is in, with what Carol or anyone else still in holds of what he wrote. If all who hold D were let in by Bob, each drops it as the revoke arrives, and there is nothing left to give back (read, notes/revoking.md Bodies).
- If his node hears of the revoke first, it drops D, today with what he had not sent. I would keep his own unsent writes until he discards them or is let in: nobody revoked him, his grant only lost its ground. What he sent only to others of Bob's is lost all the same. This bends "revoked is never held" (notes/principles.md) for his own writes alone.

**Mallory.** Bob, hostile, made Mallory admin of D before Alice revoked him. Carol's node had that grant in time, and vouches for it. Mallory stays, as she would had Alice synced D and named it.
- So the vouch must be seen. D's admins are told: "Bob was revoked from Org. Kept on Carol's word: Mallory is an admin. Keep or revoke?" Revoking Mallory undoes it.
- What Mallory did meanwhile falls unless that revoke names it.

**Bob concedes.** Bob and Carol revoked each other. Bob presses "take back". At every node Carol is in and Bob out, and nobody is asked, nodes on Bob's side included. What Bob did since Carol revoked him goes too, and Carol may restore it by hand. If both take it back, both are in.

## Why it holds
**Proved** for a node with no side. Let X be a reading of everything but H with nothing open, where each verdict has its reason, and let every act of H fall by X. Settling with H can only leave acts undecided, or agree with X:
- Reasons draw only what holds in every consistent reading, and X is one. Words add nothing to this: more words standing only strike less.
- The clause for withdrawals lets a revoke fall only where reading it as standing is inconsistent. So it does not stand in X either.

**Vouches cannot hold each other up.** A vouch is dated after the revoke it is on, and an act needs a standing ground. Two revoked friends would each have to vouch after their own revoke (modelled, all dates).

**Modelled**, with none failing:

| search | size |
|---|---|
| every small world of admins, lists, leaves, vouches and withdrawals; each one or two acts that fall by the rest taken as made up; at a new node, at one that held the rest, and after one more act | 3 people, 5 acts: 1.5 million worlds. 4 people, 4 acts: 160,000 |
| random worlds of the may-grant flag, lowerings, closes, makings, several parts in a commit, keys and an actor above; made-up acts between later honest batches | 1 million worlds, 1.8 million made-up acts, 526,000 of them vouches or withdrawals |
| honest admins who write by the rule above, hear all, then revoked ones make things up, and so on for three rounds | 30,000 worlds, 34,000 revokes, 176,000 made-up acts |
| with neither act, the rule is `loops` `Judging::Spec` | 6,000 worlds |

Each control fails: a list that keeps for good what it names, a vouch that outlives its writer, a withdrawal that counts wherever it has ground, no vouching at all, and the hand worlds' own.

## Cases that stay wrong
- **What no other admin had falls**, and so does what only those had whose own role rests on it. No rule can tell it from an act made up later (proved: the two worlds hold the same commits). An admin restores it by hand.
- **Two let in by the revoked one cannot vouch for each other.** Bob let Carol and Dave into D, and only they sync it: both fall. The same worlds as above.
- **What cannot stand beside the revoke that took it, or beside its voucher's own role, falls** though an admin had it: Bob had revoked Alice, whose revoke of him it is.
- **A vouch for a revoke may hang on its own list.** Carol revoked Alice, who had let Dave in, and her list names his grant. Erin revokes Carol without having heard of that. Dave cannot vouch for Carol's revoke: his own role would rest on a list that he himself keeps up. Somebody else has to.
- **After a user's choice in a loop**, which nothing signed supports, a made-up act can still move a later reading: 3 of 200,000 worlds with choices. The rule has this without the two acts too (notes/studies/what-stands.md, Later batches).
- **A made-up act can open a fork also at a node that held a side**, where a vouch names a revoke and not all that its list keeps: 11 of the 1.5 million worlds. It is shown, and moves nothing.
- **A vouch opens a fork that an admin had ended.** Bob and Erin revoked each other, and Alice revokes Bob, which ends it everywhere. Carol's node had heard Bob's revoke of Erin alone, and vouches for it unasked: a node with no side is asked again (modelled, `an_unasked_vouch_opens_a_fork_that_an_admin_had_ended`). A list's silence reads as "had not heard", also where it means "this goes". So keeping what anybody had, and ending a fork by revoking a party (vision/forks.md, Network-wide resolution), do not go together.
- **Leaving out does not undo.** Erin revokes Carol and leaves out what Carol had just done; any other node that had it vouches for it (modelled). What she wants gone she undoes by name.
- **A friend in good standing** vouches for a revoke of Alice that Bob, out, dates back. Alice is out at every node with all she did since that date. Carol could do so by a revoke of her own, but that one goes with Carol. After this one a fork between Alice and Bob stays until Bob is revoked once more (modelled).
- **One honest fork of two vouches**: Carol's node had Bob's revoke of Erin alone, and Erin's node his revoke of Carol alone. Somebody chooses.
- **A list that names what had fallen** lets a revoked admin's later vouch for it count. §1.8 forbids writing one, and no reader can check it.

## What it costs
- **Commits**: one vouching commit for 20 revokes in the honest worlds. At worst one per admin, revoke and thing.
- **For good**: the commit, and 32 B per act named. A revoke of an admin who had revoked others names again what those lists keep.
- **Work per revoke**: the acts it strikes, each looked up in the vouches on that revoke. A withdrawn revoke in an open loop costs two more readings of that loop.

## What it replaces
In spec/validity.md:
- **The exception for roles** goes, and with it "Nothing vouches for a role write" (notes/revoking.md). The property "what a revoker had received stands, what nobody had falls" is one sentence for grants and content.
- **Addenda are the same rule**: whoever could write a thing may vouch for a write to it. Modelled for plain content judged as an act that needs write. These clauses of §2.3 then go: not signed as W, no addendum vouches for an addendum, a role commit's is none, and plain content alone, as far as purges are concerned (argued; issues/addenda-gaps.md).
- **issues/a-grant-kept-back-and-named-counts.md** is closed by the clause on words, with no rule of its own.

What stays content's own: an addendum is sealed, while a vouch for a role is in the open, since roles are read without keys. A path granted again and snapshots stay as they are, own covers too: a list that names an own cover makes it valid, which no word does.

For content I would leave out the clause on words. There a list names every commit ever received, and each later revoke would name them again. The price: Carol's list or addendum may name a text of Bob's that nobody else ever had, and it counts when it comes out. It is one commit fixed before she was revoked, not a door. But a purge request is content too, and one held back so destroys a whole aspect when it comes out (modelled). So purge requests go with the grants. The text of it: notes/studies/vouching-spec-text.md.

**Without `until` and the finalize** this also falls out of spec/validity.md: reading a value at a `ts` (§1.1, §1.4, §1.6), the taking that gives admin until a day, the act that neither gives nor takes with its need and condition (§1.1, §1.3, §1.5), "every `until` disregarded" (§1.6, §1.9, §2.5), the shortened end in §1.8, "with no `until`" in Answered (§2.1), and their mentions in §1.7, §3 and §5.3. A lowering that leaves a role is still two acts.

## Rejected

| rule | smallest counterexample |
|---|---|
| A list keeps for good what it names | Bob makes Mallory admin and shows it to Carol alone. Carol revokes him, naming it. Alice revokes Carol, naming her revoke. Then the grant comes out, and counts |
| A word falls unless the revoke names both the act and the commit the word is in (the first study's rules 3 and 6) | not needed where lists name nothing that fell |
| A vouch counts once made | Erin, revoked, dates one back for Bob's made-up grant |
| A vouch may be dated before the revoke it is on | Erin had left. She dates a vouch to when she was admin, against a later revoke |
| Any writer vouches for a grant | a writer and a revoked admin together let anybody in |
| A vouch speaks for a commit's acts on every thing | Erin, admin of D alone, keeps Bob's grant on Org |
| Leaving takes one's revokes back | Bob revoked Carol for good reason and left a year later. Carol dates a revoke of Bob back, and is in |
| A withdrawal strikes wherever it has ground if nothing else strikes | Bob revoked Carol, Alice then Bob. Bob dates a withdrawal back, and Carol a revoke of Alice: Alice is out, unshown |
| The clause for withdrawals is asked before trust | in a loop of three a user chose a side. One it left out withdraws, and the choice turns round, unshown |
| The clause reads the revoke as standing only | a revoke falls though nothing that stands strikes it, and later readings move |
| Vouches are trusted as revokes are | readings move at once under what stood (random search) |

A loop is settled by any withdrawal in it, as if that revoke had not been made (modelled, loops of 3 to 6, every set of withdrawals).

## For Tess: a making that nobody vouches for
Yan makes M an actor, and thing T lets M write. Xia, offline, revokes Yan from M without having heard of it. If any other admin of M had the making, their node vouches and nothing is lost. If none had, M's making has fallen, and:

| option | story | what is wrong with it |
|---|---|---|
| A. M keeps its roles (today) | Zed of M goes on writing T | Bob, who reads T but not M, is told nothing of who leaves M. Yan, revoked, goes on reading and writing T through him. And if M was never an actor, Yan can date a making back once out, and switch M's roles on (modelled) |
| B. M keeps them, and shows who has a role on it to outsiders | Bob sees that Yan is out | Yan, revoked from a private M, dates a making back, and who came to M since is open to strangers |
| C. **M has no role anywhere until an admin of M vouches for the making** | Zed's writes to T are gone from view until an admin of M presses "restore". Then all are back, from the first day (modelled) | everyone with a role on M is off its things because two admins were out of touch. The admins of M are told at once |

I recommend C. It fails closed, it needs no rule beyond the two above, and one press ends it.
